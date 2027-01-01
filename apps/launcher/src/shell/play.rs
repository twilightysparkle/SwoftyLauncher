use crate::dialogs::game_edited::Edited;
use crate::features::multiplayer::RoomLaunch;
use crate::services::game::{self, Install, Launch, Owner, Probe};
use crate::services::play_checks::{self, damaged_files, gone_files};
use crate::shell::notices::{Notification, Notify};
use gpui_kit::*;
use semver::Version;
use std::path::PathBuf;
use swofty_core::addons::files::Damaged;
use swofty_core::diagnostics::quarantine;
use swofty_core::game_folder::recovery::Blocked;
use swofty_core::install::Source;
use swofty_core::platform::ea_app::Moved;
use swofty_core::session::{LaunchMode, SessionRecord};
use swofty_core::stdlib::careers::MissingRound;
use swofty_core::store::Store;
use swofty_core::updates::managed;

use super::host::{Host, Hosted, PromptHost, Prompted};
use super::launch_alerts::note_notification;
use super::probe::GameWatch;
use super::{PlayState, Seen, Shell};
use swofty_i18n::{tr, trf, trn};

/// The profile a launch plays: the room's when the room names one, else the active one.
pub(crate) fn played_profile<'a>(room: Option<&'a RoomLaunch>, active: &'a str) -> &'a str {
    room.and_then(|r| r.profile.as_deref()).unwrap_or(active)
}

#[derive(Default)]
pub(crate) struct Launching {
    pub(crate) launch: Option<Launch>,
    pub(crate) notice: Option<String>,
    pub(crate) play_pending: play_checks::Pending,
    pub(crate) restoring: bool,
    pub(crate) cancelling: bool,
    pub(crate) game_edited: Option<Edited>,
    pub(crate) steam_saves_once: bool,
    pub(crate) rtss_ack_once: bool,
    /// The player chose to start the game though its line-ups name missing entrants.
    pub(crate) entrants_ack_once: bool,
    /// The player chose to start the game though careers race tracks it won't have.
    pub(crate) tracks_ack_once: bool,
    /// The last launch ran on Steam's saves for once, which its question about missing entrants keeps.
    pub(crate) steam_saves_last: bool,
    pub(crate) played: bool,
}

/// Why a launch that shows no notice ended: a cancelled build says that it was cancelled here, for the room that
/// waited for the game.
fn ended_without_notice(failure: String) -> String {
    match failure.contains(swofty_core::game_folder::busy::CANCELLED) {
        true => tr("Cancel build was pressed on this PC").to_owned(),
        false => failure,
    }
}

/// What a Play press came to once its checks passed or stopped it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Played {
    Started,
    Stopped,
    /// A prompt is open whose Play presses Play again; a room launch waits on it.
    Asking,
}

impl Launching {
    /// Follows a running launch through one probe. Once the launch is over it is cleared and the
    /// result says why it failed, or `None` inside when the game started.
    pub(crate) fn follow(
        &mut self,
        game: &mut GameWatch,
        store: &Store,
        probe: &Probe,
    ) -> Option<Option<String>> {
        let launch = self.launch.as_mut()?;
        launch.saw_game |= game.owners.iter().any(|o| !matches!(o, Owner::Other(_)));
        launch.stage = probe.launch_stage.clone();
        let ok = launch.finished()?;
        let failed = if !ok && !launch.saw_game {
            game.blocked = Blocked::read(&store.root);
            let refused = probe
                .mods_blocked
                .as_ref()
                .is_some_and(|r| r.stage == quarantine::Stage::BeforeLaunch && r.at >= launch.at);
            let not_stock = probe
                .not_stock
                .as_ref()
                .filter(|r| r.at >= launch.at)
                .map(|r| crate::dialogs::game_edited::notice(r, game.install.as_ref().map(|i| i.source)));
            let failed = probe
                .launch_failed
                .as_ref()
                .filter(|f| f.at >= launch.at)
                .map(super::launch_alerts::launch_headline);
            self.notice = Some(match &game.blocked {
                _ if refused => tr("required mod files are missing, so F1 25 did not start").to_owned(),
                _ if not_stock.is_some() => not_stock.unwrap_or_default(),
                Some(b) if b.ours() => trn(
                    b.files.len(),
                    "a file an earlier Swofty session left in the game folder is in the way; Restore game \
                     folder clears it",
                    "{count} files an earlier Swofty session left in the game folder are in the way; \
                     Restore game folder clears them",
                ),
                Some(b) => trn(
                    b.files.len(),
                    "a file Swofty did not put in the game folder is in the way",
                    "{count} files Swofty did not put in the game folder are in the way",
                ),
                None => failed.unwrap_or_else(|| launch.failure()),
            })
            .filter(|n| !n.contains(swofty_core::game_folder::busy::CANCELLED));
            let why = self
                .notice
                .clone()
                .unwrap_or_else(|| ended_without_notice(launch.failure()));
            if self.notice.is_some() {
                crate::app::app_log::action("start F1 25").failed(&why);
            }
            Some(why)
        } else {
            None
        };
        self.launch = None;
        Some(failed)
    }

    /// The HUD customisation warning of the build this launch made, once the game shows up, unless the
    /// Play press already showed it.
    pub(crate) fn hud_editor_warning(&mut self, store: &Store) -> Option<String> {
        let launch = self.launch.as_mut().filter(|l| l.saw_game && !l.hud_checked)?;
        launch.hud_checked = true;
        play_checks::fresh_hud_editor(
            swofty_core::profile::conflicts::last(store, &launch.profile),
            launch.at,
        )
    }

    /// The imported mods whose database changes the build this launch made left out, once the game shows up, unless
    /// the Play press already showed it.
    pub(crate) fn left_out_db_warning(&mut self, store: &Store) -> Option<String> {
        let launch = self
            .launch
            .as_mut()
            .filter(|l| l.saw_game && !l.left_out_checked)?;
        launch.left_out_checked = true;
        let last = swofty_core::profile::conflicts::last(store, &launch.profile);
        play_checks::fresh_left_out_db(last.as_ref(), launch.at)
    }

    /// The cars whose engine is missing in the build this launch made, once the game shows up, unless the player was
    /// already told.
    pub(crate) fn missing_engines_warning(&mut self, store: &Store) -> Option<String> {
        let launch = self
            .launch
            .as_mut()
            .filter(|l| l.saw_game && !l.engines_checked)?;
        launch.engines_checked = true;
        let last = swofty_core::profile::conflicts::last(store, &launch.profile);
        play_checks::fresh_missing_engines(store, &launch.profile, last.as_ref(), launch.at)
    }

    /// The teams newly on a standard car, once the game shows up.
    pub(crate) fn stock_cars_warning(&mut self, store: &Store, game: &std::path::Path) -> Option<String> {
        let launch = self
            .launch
            .as_mut()
            .filter(|l| l.saw_game && !l.stock_cars_checked)?;
        launch.stock_cars_checked = true;
        play_checks::stock_cars_note(store, &launch.profile, game)
    }

    /// The missing entrants of the build a room's start made, once the game shows up, unless the Play press already
    /// showed them.
    pub(crate) fn missing_entrants_warning(&mut self, store: &Store) -> Option<String> {
        let launch = self
            .launch
            .as_mut()
            .filter(|l| l.saw_game && !l.entrants_checked)?;
        launch.entrants_checked = true;
        let last = swofty_core::profile::conflicts::last(store, &launch.profile);
        play_checks::fresh_room_missing_entrants(last.as_ref(), launch.at)
    }

    /// Clears a pending cancel once the build it waited for is gone. True when it just settled.
    pub(crate) fn cancel_settled(&mut self, was_building: bool, still_busy: bool) -> bool {
        let settled = self.cancelling && !still_busy && was_building;
        if settled {
            self.cancelling = false;
        }
        settled
    }

    pub(crate) fn play_state(
        &self,
        game: &GameWatch,
        checking_addons: bool,
        dismissed_crash: Option<&PathBuf>,
    ) -> PlayState {
        if game.owners.contains(&Owner::Active) {
            return PlayState::Running;
        }
        if game.build.is_some() {
            return PlayState::Building;
        }
        if self.play_pending.is_active() {
            return PlayState::Preparing;
        }
        if let Some(launch) = &self.launch {
            return if launch.saw_game {
                PlayState::Restoring
            } else {
                PlayState::Launching
            };
        }
        if self.restoring {
            return PlayState::Restoring;
        }
        if !game.detected {
            return PlayState::Detecting;
        }
        if let Some(owner) = game.owners.first() {
            return PlayState::Elsewhere(owner.clone());
        }
        if game.install.is_none() {
            return PlayState::NotInstalled;
        }
        if checking_addons {
            return PlayState::Checking;
        }
        match &game.session {
            Some(s)
                if s.crashed()
                    && dismissed_crash != Some(&s.dir)
                    && s.ended.is_some_and(|e| game::now_secs() - e < 1800.0) =>
            {
                PlayState::Crashed(s.clone())
            }
            _ => PlayState::Ready,
        }
    }
}

/// How long Play waits for a session module load that is already running.
const SESSION_MODULE_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// What the player already answered for one press of Play.
#[derive(Clone, Copy, Default)]
pub(crate) struct Acks {
    steam_saves_once: bool,
    rtss: bool,
    entrants: bool,
    tracks: bool,
}

/// Whether a start may stop to ask about line-ups that name missing entrants: not for a room, where the other
/// players can't see the question, and not again once it is answered.
fn asks_missing_entrants(room: bool, answered: bool) -> bool {
    !room && !answered
}

/// What a press of Play comes to before the checks run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Press {
    /// The data folder is moving, a press is already being checked, or there is no game copy.
    Ignored,
    EaAppWarn,
    WaitForConflicts,
    EaMoved(Moved),
    Check(Install),
}

impl Press {
    pub(crate) fn of(
        busy: bool,
        install: Option<&Install>,
        checking_addons: bool,
        ea_app_warn_due: impl FnOnce() -> bool,
    ) -> Self {
        let Some(install) = install.filter(|_| !busy) else {
            return Self::Ignored;
        };
        if install.source == Source::EaApp && ea_app_warn_due() {
            return Self::EaAppWarn;
        }
        if checking_addons {
            return Self::WaitForConflicts;
        }
        match &install.moved {
            Some(moved) => Self::EaMoved(moved.clone()),
            None => Self::Check(install.clone()),
        }
    }
}

/// What the Play checks' result comes to, in the order Play takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// The profile or the game copy changed while the checks ran.
    Dropped,
    AdminNeeded,
    Setup,
    ConfirmOffline,
    FirstLaunch,
    Stop(String),
    CareerTracks,
    Rtss,
    Launch,
}

impl Step {
    pub(crate) fn of(
        stale: bool,
        gate: play_checks::Gate,
        verdict: play_checks::Verdict,
        career_tracks: bool,
        rtss: bool,
    ) -> Self {
        if stale {
            return Self::Dropped;
        }
        if gate.write_blocked {
            return Self::AdminNeeded;
        }
        if !gate.setup_done {
            return Self::Setup;
        }
        if !gate.offline_accepted {
            return Self::ConfirmOffline;
        }
        if gate.first_launch {
            return Self::FirstLaunch;
        }
        match verdict {
            play_checks::Verdict::Go if career_tracks => Self::CareerTracks,
            play_checks::Verdict::Go if rtss => Self::Rtss,
            play_checks::Verdict::Go => Self::Launch,
            play_checks::Verdict::Stop(stop) => Self::Stop(stop),
        }
    }

    /// What Play came to when this step ends it; none for a launch, which says once it starts.
    pub(crate) fn played(&self) -> Option<Played> {
        match self {
            Self::Dropped | Self::AdminNeeded | Self::Setup | Self::Stop(_) => Some(Played::Stopped),
            Self::ConfirmOffline | Self::FirstLaunch | Self::CareerTracks | Self::Rtss => {
                Some(Played::Asking)
            }
            Self::Launch => None,
        }
    }

    /// Past the gate: the last launch's notice, blocked files and crash are cleared and the checks'
    /// notes shown.
    pub(crate) fn clears(&self) -> bool {
        matches!(self, Self::Stop(_) | Self::Launch)
    }
}

/// What Play opens in the window.
pub(crate) enum Prompt {
    EaAppWarn,
    EaMoved(Moved),
    AdminNeeded(Install),
    Setup,
    ConfirmOffline,
    FirstLaunch,
    CareerTracks {
        missing: Vec<MissingRound>,
        /// The stopped start was on Steam's saves for once.
        steam_saves_once: bool,
    },
    /// The addons, and whether the player already answered about the careers' missing tracks.
    Rtss(Vec<String>, bool),
    Notice(Notification),
    Damaged {
        addon: Damaged,
        /// The Play was a room's, which needs the installed version.
        room: bool,
        /// The launcher just installed it again and its files are gone again.
        reinstalled_in_vain: bool,
    },
}

pub(crate) struct PlayNeeds<'a> {
    pub(crate) store: &'a Store,
    pub(crate) profile: &'a str,
    pub(crate) game: &'a mut GameWatch,
    pub(crate) seen: &'a mut Seen,
    /// The session whose crash the play bar no longer shows.
    pub(crate) dismissed: &'a mut Option<PathBuf>,
    /// The data folder is moving; Play waits until it is done.
    pub(crate) locked: bool,
    /// The conflict check is running; Play waits for it.
    pub(crate) checking_addons: bool,
    /// Simplified for Swofty is being installed; a Play that uses it waits, or it would download it a second time.
    pub(crate) installing_addon: bool,
    pub(crate) mode: LaunchMode,
}

pub(crate) enum PlayChange {
    /// A room's Play passed its checks and started the game, or stopped.
    RoomLaunched(bool),
    /// A prompt whose Play presses Play again holds the room launch until it is answered.
    HoldRoom(RoomLaunch),
}

impl Hosted for Launching {
    type Needs<'a> = PlayNeeds<'a>;
    type Change = PlayChange;
}

impl Prompted for Launching {
    type Prompt = Prompt;
}

impl Host<Launching> for Shell {
    fn split(&mut self) -> (&mut Launching, PlayNeeds<'_>) {
        let locked = self.data_move_locked() || self.settings.clearing;
        let mode = self.launch_mode();
        (
            &mut self.launching,
            PlayNeeds {
                store: &self.store,
                profile: &self.library.profile.name,
                game: &mut self.game,
                seen: &mut self.seen,
                dismissed: &mut self.crashes.dismissed,
                locked,
                checking_addons: self.addons.conflicts.checking,
                installing_addon: self.updates.adding,
                mode,
            },
        )
    }

    fn changed(&mut self, change: PlayChange, _: &mut Context<Self>) {
        match change {
            PlayChange::RoomLaunched(started) => self.rooms.launch_result(started),
            PlayChange::HoldRoom(room) => self.rooms.game.hold(room),
        }
    }
}

impl PromptHost<Launching> for Shell {
    fn prompt(&mut self, prompt: Prompt, window: &mut Window, cx: &mut Context<Self>) {
        match prompt {
            Prompt::EaAppWarn => self.ea_app_warn(window, cx),
            Prompt::EaMoved(moved) => self.show_ea_moved(moved, window, cx),
            Prompt::AdminNeeded(install) => {
                let open = self.rooms.kept_across_restart();
                self.show_admin_needed(&install, open, window, cx)
            }
            Prompt::Setup => self.open_setup(window, cx),
            Prompt::ConfirmOffline => self.confirm_offline_play(window, cx),
            Prompt::FirstLaunch => self.first_launch_notice(window, cx),
            Prompt::CareerTracks {
                missing,
                steam_saves_once,
            } => self.ask_career_tracks(missing, steam_saves_once, window, cx),
            Prompt::Rtss(addons, tracks_ack) => self.rtss_warning(addons, tracks_ack, window, cx),
            Prompt::Notice(note) => window.notify(note, cx),
            Prompt::Damaged {
                addon,
                room,
                reinstalled_in_vain,
            } => {
                let note = self.damaged_notification(&addon, room, reinstalled_in_vain, cx);
                window.notify(note, cx);
            }
        }
    }
}

impl Launching {
    /// Play, or Play for a room: armed to go straight to the room's lobby, with the host's row ids for the
    /// build when `room` has them. Whether Play was taken up: the pre-launch checks run off the UI thread
    /// and the launch follows when they pass.
    pub(crate) fn play_for<H: PromptHost<Launching>>(
        host: &mut H,
        room: Option<RoomLaunch>,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> bool {
        let (launching, needs) = host.split();
        let busy = needs.locked || launching.play_pending.is_active();
        let store = needs.store;
        let press = Press::of(busy, needs.game.install.as_ref(), needs.checking_addons, || {
            crate::dialogs::ea_app::warn_due(store)
        });
        let stopped = |why: &str| {
            if room.is_some() {
                crate::app::app_log::note(&format!("[play] room launch stopped: {why}"));
            }
        };
        let installing = needs.installing_addon
            && managed::on_in(needs.store, played_profile(room.as_ref(), needs.profile));
        let install = match press {
            Press::Check(_) if installing => {
                stopped("Simplified for Swofty is being installed");
                let wait = Notification::info(trf!("Installing {item}…", item = managed::NAME));
                host.prompt(Prompt::Notice(wait), window, cx);
                return false;
            }
            Press::Ignored => {
                stopped("Play is busy (a check or a data folder move is running), or F1 25 was not found");
                return false;
            }
            Press::EaAppWarn => {
                stopped("the EA app warning is shown");
                host.prompt(Prompt::EaAppWarn, window, cx);
                return false;
            }
            Press::WaitForConflicts => {
                stopped("the addon conflict check is still running");
                let wait = Notification::info(tr("Play when the conflict check finishes."));
                host.prompt(Prompt::Notice(wait), window, cx);
                return false;
            }
            Press::EaMoved(moved) => {
                stopped("the EA app moved F1 25");
                host.prompt(Prompt::EaMoved(moved), window, cx);
                return false;
            }
            Press::Check(install) => install,
        };
        let (launching, needs) = host.split();
        let Some(generation) = launching.play_pending.begin() else {
            return false;
        };
        let profile = played_profile(room.as_ref(), needs.profile);
        // This press's ask only: a dialog, a cancel or a stale result must not hand it to the next Play.
        let steam_saves_once = std::mem::take(&mut launching.steam_saves_once);
        let inputs = play_checks::Inputs {
            store: needs.store.clone(),
            profile: profile.to_owned(),
            game: install.dir.clone(),
            build_id: install.build_id,
            room: room.as_ref().is_some_and(|r| !r.any_addon),
            any_room: room.is_some(),
            steam_saves_once,
        };
        let rtss_ack = std::mem::take(&mut launching.rtss_ack_once);
        let entrants_ack = std::mem::take(&mut launching.entrants_ack_once);
        let tracks_ack = std::mem::take(&mut launching.tracks_ack_once);
        let acks = Acks {
            steam_saves_once,
            rtss: rtss_ack,
            entrants: entrants_ack,
            tracks: tracks_ack,
        };
        cx.notify();
        let is_room = room.is_some();
        let (store, checking) = (inputs.store.clone(), inputs.profile.clone());
        cx.spawn_in(window, async move |this, cx| {
            let checked = cx
                .background_executor()
                .spawn(async move { play_checks::run(inputs) })
                .await;
            this.update_in(cx, |host, window, cx| {
                if !host.split().0.play_pending.finish(generation) {
                    return;
                }
                let played = Self::play_checked(host, checked, room, acks, window, cx);
                if is_room && played != Played::Asking {
                    host.changed(PlayChange::RoomLaunched(played == Played::Started), cx);
                }
                cx.notify();
            })
            .ok();
            let (notes, lines) = cx
                .background_executor()
                .spawn(async move { play_checks::late_textures(&store, &checking) })
                .await;
            for line in &lines {
                crate::app::app_log::note(line);
            }
            if !notes.is_empty() {
                this.update_in(cx, |host, window, cx| {
                    for note in &notes {
                        host.prompt(Prompt::Notice(note_notification(note)), window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
        true
    }

    fn play_checked<H: PromptHost<Launching>>(
        host: &mut H,
        checked: play_checks::Checked,
        room: Option<RoomLaunch>,
        acks: Acks,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> Played {
        crate::app::app_log::note(&checked.timings.line());
        for line in &checked.lines {
            crate::app::app_log::note(line);
        }
        let (launching, needs) = host.split();
        let hud_noted = checked.hud_noted;
        let left_out_noted = checked.left_out_noted;
        let entrants_noted = checked.entrants_noted;
        let reinstalled_in_vain = checked.reinstalled_in_vain;
        let stale = played_profile(room.as_ref(), needs.profile) != checked.profile
            || needs.game.install.as_ref().map(|i| &i.dir) != Some(&checked.game);
        let rtss = if acks.rtss { Vec::new() } else { checked.rtss };
        let career_tracks = if acks.tracks {
            Vec::new()
        } else {
            checked.career_tracks
        };
        let step = Step::of(
            stale,
            checked.gate,
            checked.verdict,
            !career_tracks.is_empty(),
            !rtss.is_empty(),
        );
        let Some(install) = needs.game.install.clone().filter(|_| step != Step::Dropped) else {
            crate::app::app_log::note("[play] dropped: the profile or game copy changed during the checks");
            return Played::Stopped;
        };
        let (notes, damaged) = if step.clears() {
            launching.notice = None;
            launching.game_edited = None;
            needs.game.blocked = None;
            Blocked::clear(&needs.store.root).ok();
            needs.seen.blocked = game::blocked_at(&needs.store.root).unwrap_or(0.0);
            *needs.dismissed = needs.game.session.as_ref().map(|s| s.dir.clone());
            (checked.notes, checked.damaged)
        } else {
            (Vec::new(), Vec::new())
        };
        let played = step.played();
        let prompt = match step {
            Step::AdminNeeded => Some(Prompt::AdminNeeded(install.clone())),
            Step::Setup => {
                crate::app::app_log::note(
                    "[play] stopped: the launcher's setup is not finished; setup opens",
                );
                Some(Prompt::Setup)
            }
            Step::ConfirmOffline => Some(Prompt::ConfirmOffline),
            Step::FirstLaunch => Some(Prompt::FirstLaunch),
            Step::CareerTracks => Some(Prompt::CareerTracks {
                missing: career_tracks,
                steam_saves_once: acks.steam_saves_once,
            }),
            Step::Rtss => Some(Prompt::Rtss(rtss, acks.tracks)),
            Step::Stop(stop) => {
                crate::app::app_log::scrubbed(&format!("[play] stopped: {stop}"));
                launching.notice = Some(stop);
                None
            }
            Step::Dropped | Step::Launch => None,
        };
        for note in &notes {
            host.prompt(Prompt::Notice(note_notification(note)), window, cx);
        }
        for d in damaged.into_iter().filter(Damaged::stops_play) {
            let room = room.is_some();
            let prompt = Prompt::Damaged {
                reinstalled_in_vain: reinstalled_in_vain && d.id == managed::ID,
                addon: d,
                room,
            };
            host.prompt(prompt, window, cx);
        }
        if let Some(played) = played {
            if let Some(prompt) = prompt {
                host.prompt(prompt, window, cx);
            }
            if played == Played::Asking
                && let Some(room) = room
            {
                host.changed(PlayChange::HoldRoom(room), cx);
            }
            return played;
        }
        if let Some(d) = swofty_core::diagnostics::known_problems::outdated_exe(install.version().as_deref())
        {
            let outdated = Notification::warning(d.text()).title(d.title).autohide(false);
            host.prompt(Prompt::Notice(outdated), window, cx);
        }
        if let Some(short) = crate::features::settings::low_space_warning(checked.room) {
            let text = trf!(
                "{short} Settings shows what takes the room and clears old logs.",
                short = short
            );
            crate::app::app_log::note(&format!("play: {text}"));
            let low = Notification::warning(text)
                .title(tr("Low on disk space"))
                .autohide(false);
            host.prompt(Prompt::Notice(low), window, cx);
        }
        let (launching, needs) = host.split();
        // Rooms always request their own launch. Loading the room plugin on normal Play
        // takes the request queue before Time Trial can register its leaderboard reader.
        let armed = room.as_ref().map(|_| {
            swofty_core::online::multiplayer::client::launch_env_value(&needs.store.root, SESSION_MODULE_WAIT)
        });
        match Launch::start(
            needs.store,
            played_profile(room.as_ref(), needs.profile),
            &install,
            needs.mode,
            armed.as_deref(),
            room.as_ref().and_then(|r| r.row_ids.as_deref()),
            room.as_ref().map(|r| r.direct_start.as_str()),
            acks.steam_saves_once,
            asks_missing_entrants(room.is_some(), acks.entrants),
        ) {
            Ok(mut l) => {
                l.hud_checked = hud_noted;
                l.left_out_checked = left_out_noted;
                l.entrants_checked = entrants_noted || room.is_none();
                launching.steam_saves_last = acks.steam_saves_once;
                launching.launch = Some(l);
                Played::Started
            }
            Err(e) => {
                needs.seen.launch_failed = game::now_secs();
                let failed = Notification::error(e)
                    .title(tr("Could not launch F1 25"))
                    .autohide(false);
                host.prompt(Prompt::Notice(failed), window, cx);
                Played::Stopped
            }
        }
    }

    /// Plays again after the question about missing entrants, on the saves the stopped start used.
    pub(crate) fn play_with_missing_entrants<H: PromptHost<Launching>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        let launching = host.split().0;
        launching.entrants_ack_once = true;
        launching.tracks_ack_once = true;
        launching.steam_saves_once = launching.steam_saves_last;
        if !Self::play_for(host, None, window, cx) {
            let launching = host.split().0;
            launching.entrants_ack_once = false;
            launching.tracks_ack_once = false;
            launching.steam_saves_once = false;
        }
    }

    pub(crate) fn play_with_steam_saves<H: PromptHost<Launching>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        host.split().0.steam_saves_once = true;
        if !Self::play_for(host, None, window, cx) {
            host.split().0.steam_saves_once = false;
        }
    }
}

impl Shell {
    /// What Play shows for an addon with damaged files that stop it, with a Reinstall button
    /// when the launcher installs it or the Addon Browser offers it.
    fn damaged_notification(
        &self,
        d: &Damaged,
        room: bool,
        in_vain: bool,
        cx: &mut Context<Self>,
    ) -> Notification {
        let keep = room.then(|| d.version.clone());
        let ours = d.id == managed::ID;
        let offered = ours || self.browser.offers(&d.id, keep.as_ref());
        let gone = d.program_missing();
        let body = match (gone, offered) {
            _ if in_vain => trf!(
                "{files}, right after the launcher installed {name} again. An antivirus most likely removes it. Allow the folder {folder} in your antivirus, then press Play.",
                files = damaged_files(d),
                name = d.name,
                folder = d.dir.display()
            ),
            (Some(path), true) => trf!(
                "{path} is gone, most likely removed by an antivirus. Restore it from the antivirus's quarantine and allow the folder {folder}. If it isn't in quarantine, allow the folder first, then reinstall {name}.",
                path = path,
                folder = d.dir.display(),
                name = d.name
            ),
            (Some(path), false) => trf!(
                "{path} is gone, most likely removed by an antivirus. Restore it from the antivirus's quarantine and allow the folder {folder}, then press Play.",
                path = path,
                folder = d.dir.display()
            ),
            (None, true) => trf!(
                "{files}. Reinstall it to put its files back.",
                files = damaged_files(d)
            ),
            (None, false) => trf!(
                "{files}. Install it again from the file you installed it from.",
                files = damaged_files(d)
            ),
        };
        let title = match gone {
            Some(_) => trf!("{name} is missing its program", name = d.name),
            None => trf!("{name} is damaged", name = d.name),
        };
        let note = Notification::error(body).title(title).autohide(false);
        if !offered {
            return note;
        }
        let (shell, id) = (cx.entity().downgrade(), d.id.clone());
        let version = d.version.clone();
        note.action(tr("Reinstall"), move |window, cx| {
            shell
                .update(cx, |s, cx| match ours {
                    true => s.reinstall_managed(version.clone(), window, cx),
                    false => {
                        crate::features::browser::Browser::enqueue_version(s, &id, keep.as_ref(), cx);
                    }
                })
                .ok();
        })
    }

    /// Downloads Simplified for Swofty again and installs it over the damaged copy.
    fn reinstall_managed(&mut self, version: Version, window: &mut Window, cx: &mut Context<Self>) {
        if self.updates.adding {
            return;
        }
        self.updates.adding = true;
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let release = managed::release_of(&store, &version, std::time::Duration::from_secs(60))
                        .map_err(|e| e.to_string())?;
                    managed::install_again(&store, &release).map_err(|e| e.to_string())
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.updates.adding = false;
                let failed = |text: String| {
                    Notification::error(text)
                        .title(trf!("Could not install {name}", name = managed::NAME))
                        .autohide(false)
                };
                let note = match result {
                    Ok((version, gone)) if gone.is_empty() => {
                        s.reload(cx);
                        Notification::success(trf!(
                            "Installed {name} {version}",
                            name = managed::NAME,
                            version = version
                        ))
                    }
                    Ok((_, gone)) => failed(trf!(
                        "{files}, right after the launcher installed {name} again. An antivirus most likely removes it. Allow the folder {folder} in your antivirus, then press Play.",
                        files = gone_files(&gone),
                        name = managed::NAME,
                        folder = s.store.addons_dir().join(managed::ID).display()
                    )),
                    Err(e) => {
                        crate::app::app_log::action("install addon")
                            .addon(managed::ID)
                            .failed(&e);
                        failed(e)
                    }
                };
                window.notify(note, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn play_state(&self) -> PlayState {
        self.launching.play_state(
            &self.game,
            self.addons.conflicts.checking,
            self.crashes.dismissed.as_ref(),
        )
    }

    pub(crate) fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.launching.played = true;
        self.games.invited = None;
        let room = self.rooms.game.take_held();
        let is_room = room.is_some();
        if !Launching::play_for(self, room, window, cx) && is_room {
            self.rooms.launch_result(false);
        }
    }

    pub(crate) fn saves_refused(&self) -> Option<&SessionRecord> {
        self.game.session.as_ref().filter(|s| {
            s.exit_code == Some(swofty_core::saves::launcher::EXIT)
                && self.crashes.dismissed.as_ref() != Some(&s.dir)
                && s.ended.is_some_and(|e| game::now_secs() - e < 1800.0)
        })
    }

    pub(crate) fn launch_mode(&self) -> LaunchMode {
        if self.prefs.vr_profiles.contains(&self.library.profile.name) {
            LaunchMode::Vr
        } else {
            LaunchMode::Normal
        }
    }

    /// The game switcher: play another copy of F1 25.
    pub(crate) fn use_copy(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.launching.play_pending.cancel();
        let mut config = self.store.config();
        swofty_core::game_folder::copies::set_active(&mut config, &dir);
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
            return;
        }
        if let Some(copy) = self.game.copies.iter().find(|c| c.dir == dir) {
            self.game.install = Some(copy.clone());
            crate::app::app_log::set_game(Some(&copy.dir));
        }
        self.game.attribute();
        self.launching.notice = None;
        self.game.rediscover = true;
        self.reload(cx);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use swofty_core::install::Source;

    use super::{Launching, Played, Press, Step, ended_without_notice};

    #[test]
    fn only_a_start_of_the_players_own_asks_about_missing_entrants_and_only_once() {
        assert!(super::asks_missing_entrants(false, false));
        assert!(!super::asks_missing_entrants(false, true));
        assert!(!super::asks_missing_entrants(true, false));
    }

    #[test]
    fn a_room_launch_plays_the_room_profile_and_others_the_active_one() {
        use crate::features::multiplayer::RoomLaunch;
        let room = RoomLaunch {
            row_ids: None,
            profile: Some("-room".into()),
            direct_start: "lobby".into(),
            any_addon: false,
        };
        assert_eq!(super::played_profile(Some(&room), "mine"), "-room");
        let hosting = RoomLaunch {
            profile: None,
            ..room
        };
        assert_eq!(super::played_profile(Some(&hosting), "mine"), "mine");
        assert_eq!(super::played_profile(None, "mine"), "mine");
    }
    use crate::services::game::{Copies, Install, Owner};
    use crate::services::play_checks::{Gate, Verdict};
    use crate::shell::PlayState;
    use crate::shell::probe::GameWatch;
    use swofty_core::platform::ea_app::Moved;

    fn install(dir: &str) -> Install {
        Install {
            dir: PathBuf::from(dir),
            build_id: None,
            exe_version: None,
            mode: String::new(),
            via_steam: true,
            manual: false,
            source: Source::Steam,
            moved: None,
        }
    }

    fn found(active: &str) -> Copies {
        Copies {
            all: vec![install(active)],
            active: Some(install(active)),
            missing: Vec::new(),
        }
    }

    #[test]
    fn copies_count_as_changed_until_first_seen_and_when_play_moves() {
        let mut game = GameWatch::new();
        assert!(game.take_copies(found("a")));
        assert!(game.detected);
        assert!(!game.take_copies(found("a")));
        assert!(game.take_copies(found("b")));
        assert_eq!(game.install, Some(install("b")));
    }

    #[test]
    fn play_waits_for_detection_then_needs_an_install() {
        let launching = Launching::default();
        let mut game = GameWatch::new();
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::Detecting
        ));
        game.detected = true;
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::NotInstalled
        ));
        game.take_copies(found("a"));
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::Ready
        ));
        assert!(matches!(
            launching.play_state(&game, true, None),
            PlayState::Checking
        ));
    }

    #[test]
    fn a_running_game_outranks_a_build_and_a_build_outranks_restoring() {
        let mut launching = Launching::default();
        let mut game = GameWatch::new();
        game.take_copies(found("a"));
        launching.restoring = true;
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::Restoring
        ));
        game.build = Some(Default::default());
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::Building
        ));
        game.owners = vec![Owner::Active];
        assert!(matches!(
            launching.play_state(&game, false, None),
            PlayState::Running
        ));
    }

    #[test]
    fn a_cancelled_build_says_it_was_cancelled_here() {
        let cancelled = format!(
            "the wrapper exited (exit code: 1) before the game started: {}",
            swofty_core::game_folder::busy::CANCELLED
        );
        assert_eq!(
            ended_without_notice(cancelled),
            "Cancel build was pressed on this PC"
        );
        assert_eq!(
            ended_without_notice("the wrapper exited".into()),
            "the wrapper exited"
        );
    }

    #[test]
    fn a_cancel_settles_once_the_build_is_gone() {
        let mut launching = Launching {
            cancelling: true,
            ..Default::default()
        };
        assert!(!launching.cancel_settled(true, true));
        assert!(launching.cancelling);
        assert!(launching.cancel_settled(true, false));
        assert!(!launching.cancelling);
        assert!(!launching.cancel_settled(true, false));
    }

    const PASSED: Gate = Gate {
        write_blocked: false,
        setup_done: true,
        offline_accepted: true,
        first_launch: false,
    };

    #[test]
    fn checks_that_pass_launch_the_game() {
        let step = Step::of(false, PASSED, Verdict::Go, false, false);
        assert_eq!(step, Step::Launch);
        assert_eq!(step.played(), None);
        assert!(step.clears());
    }

    #[test]
    fn a_profile_or_copy_changed_during_the_checks_drops_the_press() {
        let blocked = Gate {
            write_blocked: true,
            ..PASSED
        };
        let step = Step::of(true, blocked, Verdict::Go, false, false);
        assert_eq!(step, Step::Dropped);
        assert_eq!(step.played(), Some(Played::Stopped));
        assert!(!step.clears());
    }

    #[test]
    fn a_folder_it_cannot_write_asks_for_admin_before_anything_else() {
        let gate = Gate {
            write_blocked: true,
            setup_done: false,
            offline_accepted: false,
            first_launch: true,
        };
        let step = Step::of(false, gate, Verdict::Stop("no".into()), false, false);
        assert_eq!(step, Step::AdminNeeded);
        assert_eq!(step.played(), Some(Played::Stopped));
        assert!(!step.clears());
    }

    #[test]
    fn unfinished_setup_opens_setup_and_stops() {
        let gate = Gate {
            setup_done: false,
            offline_accepted: false,
            ..PASSED
        };
        let step = Step::of(false, gate, Verdict::Go, false, false);
        assert_eq!(step, Step::Setup);
        assert_eq!(step.played(), Some(Played::Stopped));
        assert!(!step.clears());
    }

    #[test]
    fn the_offline_terms_and_the_first_launch_notice_ask_and_hold_a_room() {
        let offline = Gate {
            offline_accepted: false,
            first_launch: true,
            ..PASSED
        };
        assert_eq!(
            Step::of(false, offline, Verdict::Go, false, false),
            Step::ConfirmOffline
        );
        let first = Gate {
            first_launch: true,
            ..PASSED
        };
        assert_eq!(
            Step::of(false, first, Verdict::Go, false, false),
            Step::FirstLaunch
        );
        for step in [Step::ConfirmOffline, Step::FirstLaunch] {
            assert_eq!(step.played(), Some(Played::Asking));
            assert!(!step.clears());
        }
    }

    #[test]
    fn rtss_with_an_overlay_addon_asks_before_launching_but_never_over_a_stop() {
        let step = Step::of(false, PASSED, Verdict::Go, false, true);
        assert_eq!(step, Step::Rtss);
        assert_eq!(step.played(), Some(Played::Asking));
        assert!(!step.clears());
        assert_eq!(Step::of(false, PASSED, Verdict::Go, false, false), Step::Launch);
        assert_eq!(
            Step::of(false, PASSED, Verdict::Stop("no".into()), false, true),
            Step::Stop("no".into())
        );
    }

    #[test]
    fn careers_whose_tracks_are_missing_ask_before_rtss_does_and_never_over_a_stop() {
        let step = Step::of(false, PASSED, Verdict::Go, true, true);
        assert_eq!(step, Step::CareerTracks);
        assert_eq!(step.played(), Some(Played::Asking));
        assert!(!step.clears());
        assert_eq!(
            Step::of(false, PASSED, Verdict::Stop("no".into()), true, false),
            Step::Stop("no".into())
        );
    }

    #[test]
    fn a_stop_verdict_shows_its_reason_on_the_play_bar() {
        let step = Step::of(
            false,
            PASSED,
            Verdict::Stop("a mod is broken".into()),
            false,
            false,
        );
        assert_eq!(step, Step::Stop("a mod is broken".into()));
        assert_eq!(step.played(), Some(Played::Stopped));
        assert!(step.clears());
    }

    fn ea_app(moved: Option<Moved>) -> Install {
        Install {
            source: Source::EaApp,
            moved,
            ..install("ea")
        }
    }

    #[test]
    fn a_press_while_busy_or_without_a_game_copy_is_ignored() {
        let steam = install("a");
        assert_eq!(Press::of(true, Some(&steam), false, || true), Press::Ignored);
        assert_eq!(Press::of(false, None, false, || true), Press::Ignored);
        assert_eq!(
            Press::of(false, Some(&steam), false, || true),
            Press::Check(steam)
        );
    }

    #[test]
    fn an_ea_app_copy_warns_once_before_the_checks() {
        let ea = ea_app(None);
        assert_eq!(Press::of(false, Some(&ea), true, || true), Press::EaAppWarn);
        assert_eq!(Press::of(false, Some(&ea), false, || false), Press::Check(ea));
    }

    #[test]
    fn a_running_conflict_check_holds_the_press() {
        let steam = install("a");
        assert_eq!(
            Press::of(false, Some(&steam), true, || true),
            Press::WaitForConflicts
        );
    }

    #[test]
    fn a_moved_ea_app_copy_shows_where_it_went() {
        let moved = Moved {
            dir: PathBuf::from("new"),
            recorded: PathBuf::from("old"),
            there: false,
        };
        let ea = ea_app(Some(moved.clone()));
        assert_eq!(
            Press::of(false, Some(&ea), false, || false),
            Press::EaMoved(moved)
        );
    }
}
