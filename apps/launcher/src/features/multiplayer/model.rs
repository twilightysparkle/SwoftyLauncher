use std::path::Path;
use std::time::Duration;

use swofty_core::online::modules::Unavailable;
use swofty_core::online::modules::newer::Newer;
use swofty_core::online::multiplayer::client::Local;
use swofty_core::online::multiplayer::matching::{
    self, Barred, Blocker, LeftOff, Need, Own, Plan, RoomCheck, Unlisted,
};
use swofty_core::online::multiplayer::types::FixStep;
use swofty_core::online::multiplayer::types::{
    GameStatus, MemberStage, MemberState, Phase, Problem, Progress, RoomAddon, RoomContent, RoomInfo,
    RoomSettings, RoomSummary, Screen, SessionState, SessionStep, Step, StepState,
};
use swofty_core::platform::app_control::Blocker as Blocks;
use swofty_i18n::{tr, trf, trn};

use super::career::{career_step_title, is_career, keeps_detail, skips_step};
use crate::shell::Page;
use crate::shell::tabs::after_access;

/// Where the game is, in the page header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GameState {
    NotRunning,
    MainMenu,
    LanLobby,
    Busy,
}

impl GameState {
    pub(crate) fn of(running: bool, status: Option<&GameStatus>) -> Self {
        if !running {
            return Self::NotRunning;
        }
        match status.map(|s| s.screen) {
            Some(Screen::MainMenu) => Self::MainMenu,
            Some(Screen::LanLobby) => Self::LanLobby,
            Some(Screen::Other) | None => Self::Busy,
        }
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::NotRunning => tr("F1 25 isn't running"),
            Self::MainMenu => tr("F1 25 is on the main menu"),
            Self::LanLobby => tr("F1 25 is in a lobby"),
            Self::Busy => tr("F1 25 is busy"),
        }
    }
}

/// The room row's second line: host and players.
pub(crate) fn room_meta_players(room: &RoomSummary) -> String {
    trf!(
        "{members}/{seats} players",
        members = room.members,
        seats = room.max_members
    )
}

/// This player's side as a room's status reads it: the own profile's digest and gameplay addons when that
/// profile reads, and what the player has to match a host with, which needs no profile.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OwnPrint {
    pub(crate) digest: Option<String>,
    pub(crate) addons: Vec<RoomAddon>,
    pub(crate) matching: Option<Own>,
}

impl OwnPrint {
    pub(crate) fn of(local: Option<&Local>, matching: Option<Own>) -> Self {
        Self {
            digest: local.map(Local::digest),
            addons: local
                .iter()
                .flat_map(|l| &l.fingerprint.addons)
                .map(|a| RoomAddon {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    ..RoomAddon::default()
                })
                .collect(),
            matching,
        }
    }
}

/// What joining a room takes, from a listing that names the host's versions.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fit {
    /// The listing or this player's side doesn't say enough.
    Unknown,
    /// Joining installs `installs` addons from the Addon Browser and plays the host's addons, in the host's
    /// order, with the host's settings.
    Joins { installs: usize, replaces: Vec<String> },
    /// What stops the join, as the row and the View say it.
    Blocked(String),
}

pub(crate) fn room_fit(room: &RoomSummary, mine: Option<&OwnPrint>) -> Fit {
    let (Some(listing), Some(own)) = (room.addons.as_ref(), mine.and_then(|m| m.matching.as_ref())) else {
        return Fit::Unknown;
    };
    let Some(addons) = matching::listed_addons(listing) else {
        return Fit::Unknown;
    };
    let plan = matching::plan(
        &addons,
        listing.launcher.as_deref(),
        matching::HostGame {
            exe_sha256: listing.game.as_deref(),
            version: listing.game_version.as_deref(),
        },
        listing.dlc,
        own,
    );
    fit_of(&plan)
}

pub(crate) fn fit_of(plan: &Plan) -> Fit {
    if let Some(first) = plan.blockers.first() {
        return Fit::Blocked(blocker_line(first));
    }
    Fit::Joins {
        installs: plan.installs.len(),
        replaces: replace_lines(plan),
    }
}

/// What stops a join, one sentence.
pub(crate) fn blocker_line(b: &Blocker) -> String {
    match b {
        Blocker::Launcher {
            host,
            host_older: true,
        } => trf!(
            "The host plays on Swofty Launcher {version}, older than yours; ask them to update it",
            version = host
        ),
        Blocker::Launcher { host, .. } => trf!(
            "The host plays on Swofty Launcher {version}; update to the same version to join",
            version = host
        ),
        Blocker::Game => tr("Your F1 25 is another version than the host's").to_owned(),
        Blocker::Dlc => tr("Your F1 25 content differs from the host's").to_owned(),
        Blocker::Managed {
            name,
            version,
            mine: Some(mine),
        } if mine < version => trf!(
            "Your {name} is {mine} and the host has {version}; press Update in Swofty Launcher, restarting it first if Play doesn't say Update",
            name = name,
            mine = mine,
            version = version
        ),
        Blocker::Managed {
            name,
            version,
            mine: Some(mine),
        } => trf!(
            "The host's {name} is {version}, older than your {mine}; ask them to press Update in Swofty Launcher, restarting it first if Play doesn't say Update",
            name = name,
            version = version,
            mine = mine
        ),
        Blocker::Managed { name, mine: None, .. } => trf!(
            "You don't have {name} yet. Swofty Launcher installs it by itself: restart it, wait for that to finish, then join",
            name = name
        ),
        Blocker::Builtin { name, version } => trf!(
            "The host's launcher has {name} {version} built in; update to the same version to join",
            name = name,
            version = version
        ),
        Blocker::Addon {
            name,
            version,
            why: Unlisted::NotListed,
        } => trf!(
            "{name} {version} isn't on the Addon Browser",
            name = name,
            version = version
        ),
        Blocker::Addon {
            name,
            version,
            why: Unlisted::OtherCopy,
        } => trf!(
            "The Addon Browser's {name} {version} isn't the host's copy",
            name = name,
            version = version
        ),
        Blocker::Addon {
            name,
            version,
            why: Unlisted::NeedsLauncher,
        } => trf!(
            "{name} {version} needs another Swofty Launcher",
            name = name,
            version = version
        ),
    }
}

/// One line per install that replaces a copy the player has.
pub(crate) fn replace_lines(plan: &Plan) -> Vec<String> {
    plan.installs
        .iter()
        .filter_map(|i| {
            let mine = i.replaces.as_ref()?;
            Some(trf!(
                "Installs {name} {version}, replacing your {mine}",
                name = i.name(),
                version = i.version.version,
                mine = mine
            ))
        })
        .collect()
}

/// One line per cosmetic addon a room can't use: its name and why.
pub(crate) fn barred_lines(left_off: &[LeftOff]) -> Vec<String> {
    left_off
        .iter()
        .map(|l| {
            let why = match l.why {
                Barred::NotListed => tr("not in the Addon Browser"),
                Barred::Changed => tr("files changed since it was installed"),
                Barred::NoList => tr("install it again from the Addon Browser"),
                Barred::Unreachable => tr("the Addon Browser can't be reached"),
            };
            trf!("{name}: {why}", name = l.name, why = why)
        })
        .collect()
}

pub(crate) fn left_off_title(count: usize) -> String {
    trn(
        count,
        "{count} cosmetic addon of yours is off in this room",
        "{count} cosmetic addons of yours are off in this room",
    )
}

/// What the create popup says of the profile's addons. Only [`CreateCheck::Ready`] lets the room be created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CreateCheck<'a> {
    Checking,
    Ready,
    /// A public room, with addons the Addon Browser doesn't list.
    Unlisted(&'a [String]),
    /// Cosmetic addons a public room can't use.
    Barred(&'a [LeftOff]),
    /// These can't be checked, as the Addon Browser's listing can't be read.
    Unreachable(Vec<String>),
}

pub(crate) fn create_check(public: bool, check: Option<&RoomCheck>) -> CreateCheck<'_> {
    let Some(check) = check else {
        return CreateCheck::Checking;
    };
    let unlisted = !check.unlisted.is_empty();
    if !public || (!unlisted && check.barred.is_empty()) {
        CreateCheck::Ready
    } else if !check.listing {
        CreateCheck::Unreachable(match unlisted {
            true => check.unlisted.clone(),
            false => check.barred.iter().map(|l| l.name.clone()).collect(),
        })
    } else if unlisted {
        CreateCheck::Unlisted(&check.unlisted)
    } else {
        CreateCheck::Barred(&check.barred)
    }
}

/// One of the host's addons as a room's addon strip shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    /// What joining does about it, when the listing names the host's versions and this player's side reads.
    pub(crate) mark: Option<Mark>,
}

/// The host's addons a room's strip shows, built-in ones left out, each marked by what joining does about it
/// as [`room_fit`] judges it. A listing from a server that names no addons gives its tracks, unmarked.
pub(crate) fn room_tiles(room: &RoomSummary, mine: Option<&OwnPrint>) -> Vec<Tile> {
    let Some(listing) = room.addons.as_ref() else {
        return Vec::new();
    };
    if listing.list.is_empty() {
        return listing
            .tracks
            .iter()
            .map(|name| Tile {
                id: name.clone(),
                name: name.clone(),
                version: None,
                mark: None,
            })
            .collect();
    }
    let marks: Option<Vec<Mark>> = mine.and_then(|m| m.matching.as_ref()).and_then(|own| {
        let addons = matching::listed_addons(listing)?;
        let needs = matching::needs(&addons, listing.launcher.as_deref(), own);
        Some(
            needs
                .iter()
                .map(|need| match need {
                    Need::Have => Mark::Have,
                    Need::Install(_) => Mark::Installs,
                    Need::Blocked(_) => Mark::Lacks,
                })
                .collect(),
        )
    });
    listing
        .list
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.builtin)
        .map(|(i, a)| Tile {
            id: a.id.clone(),
            name: a.name.clone(),
            version: a.version.clone(),
            mark: marks.as_ref().and_then(|m| m.get(i).copied()),
        })
        .collect()
}

/// One thing joining a room does, as the join popup lists it before the player joins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JoinStep {
    pub(crate) title: String,
    pub(crate) detail: String,
}

/// What joining `room` does, as [`room_fit`] judges it: download what the host's addons need, play them in a
/// profile of the room's own, and start F1 25 in the host's lobby, restarting it when it is `running`. Every
/// listed room is a race room: a career room is joined by its code.
pub(crate) fn join_steps(room: &RoomSummary, fit: &Fit, running: bool) -> Vec<JoinStep> {
    let plain = room.addons.as_ref().is_some_and(|a| a.count == 0);
    let download = match fit {
        _ if plain => tr("The host plays F1 25 without addons, so there's nothing to download.").to_owned(),
        Fit::Joins { installs: 0, .. } => tr("You already have every addon the host uses.").to_owned(),
        Fit::Joins { installs, .. } => trn(
            *installs,
            "{count} addon comes from the Addon Browser.",
            "{count} addons come from the Addon Browser.",
        ),
        Fit::Blocked(why) => why.clone(),
        Fit::Unknown => tr("Anything you're missing comes from the Addon Browser.").to_owned(),
    };
    vec![
        JoinStep {
            title: step_title("addons", false),
            detail: download,
        },
        JoinStep {
            title: tr("Making a profile for this room").to_owned(),
            detail: tr("Only the host's addons, in the host's order. Your own profiles stay as they are.")
                .to_owned(),
        },
        JoinStep {
            title: trf!("Starting F1 25 in {host}'s lobby", host = room.host.name),
            detail: if running {
                tr("F1 25 is open, so it restarts for the room.")
            } else {
                tr("F1 25 opens straight into the room's lobby.")
            }
            .to_owned(),
        },
    ]
}

/// How a room's addon strip marks an addon: what joining does about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Have,
    /// Joining installs it from the Addon Browser.
    Installs,
    Lacks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Working,
    Good,
    Blocked,
    Over,
}

pub(crate) const STEPS: [Step; 6] = [
    Step::SigningIn,
    Step::Joining,
    Step::Connecting,
    Step::StartingGame,
    Step::Loading,
    Step::InLobby,
];

pub(crate) fn step_number(step: Step) -> usize {
    STEPS.iter().position(|s| *s == step).unwrap_or(0)
}

/// A step's name on the status card of a session that reports no steps.
pub(crate) fn step_name(step: Step) -> &'static str {
    match step {
        Step::SigningIn => tr("Signing in"),
        Step::Joining => tr("Joining"),
        Step::Connecting => tr("Connecting"),
        Step::StartingGame => tr("Starting F1 25"),
        Step::Loading => tr("Loading"),
        Step::InLobby => tr("In the lobby"),
    }
}

/// What the status area shows: the step, how far along, and the problem when there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub(crate) tone: Tone,
    pub(crate) progress: Progress,
    pub(crate) problem: Option<Problem>,
    pub(crate) hint: Option<&'static str>,
}

pub(crate) fn room_status(state: &SessionState) -> Status {
    let mut progress = state.step();
    progress.label = wait_in_language(progress.label);
    if let Phase::Ended(why) = &state.phase {
        return Status {
            tone: Tone::Over,
            progress: Progress {
                label: crate::ui::format::capitalised(why),
                ..progress
            },
            problem: None,
            hint: None,
        };
    }
    let problem = match state.steps.iter().find(|s| s.state == StepState::Failed) {
        Some(step) if online_check_failed(step) => Some(failure(step, state.problem.as_ref())),
        _ => state.problem.clone().map(in_language),
    };
    let (tone, hint) = match (&problem, progress.step) {
        (Some(_), _) => (Tone::Blocked, None),
        (None, Step::InLobby) => (Tone::Good, Some(lobby_hint(state.host, &state.phase))),
        (None, _) => (Tone::Working, None),
    };
    Status {
        tone,
        progress,
        problem,
        hint,
    }
}

/// Whether the room offers to show the game: it starts under its cover, which hides whatever the game asks.
pub(crate) fn shows_game_button(state: &SessionState) -> bool {
    state.game.as_ref().is_some_and(GameStatus::covered)
}

/// What the player does next once everyone is in F1 25's lobby.
pub(crate) fn lobby_hint(host: bool, phase: &Phase) -> &'static str {
    match (host, phase) {
        (true, Phase::Racing) => tr("Mark the race over when everyone is back in the lobby."),
        (true, _) => tr("Pick tracks and settings in F1 25's lobby, then start the race there."),
        (false, _) => tr("The host picks the tracks and starts the race."),
    }
}

/// A step's title, by the id the module names it with. A step this launcher doesn't know shows its id.
pub(crate) fn step_title(id: &str, host: bool) -> String {
    let title = match (id, host) {
        ("account", _) => tr("Log in"),
        ("room", true) => tr("Open the room"),
        ("room", false) => tr("Join the room"),
        ("addons", true) => tr("Check your addons"),
        ("addons", false) => tr("Downloading to match host"),
        ("build", _) => tr("Build the game"),
        ("game", _) => tr("Start F1 25"),
        ("network", _) => tr("Connect to the players"),
        ("lobby", true) => tr("Open the lobby"),
        ("lobby", false) => tr("Join the host's lobby"),
        ("race", _) => tr("Race"),
        (other, _) => return crate::ui::format::capitalised(&other.replace('_', " ")),
    };
    title.to_owned()
}

/// One row of the room's step list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StepRow {
    pub(crate) id: String,
    pub(crate) title: String,
    /// A state this launcher doesn't know reads as pending.
    pub(crate) state: StepState,
    /// A done step with a problem the session goes on with ([`SessionStep::warns`]).
    pub(crate) warning: bool,
    /// Shown under an active, failed, skipped or warning step.
    pub(crate) detail: Option<String>,
    /// The step comes after a failed one, so the session stopped before it.
    pub(crate) dimmed: bool,
    /// What stopped a failed step, which the card's problem buttons act on, or what a warning step warns of.
    pub(crate) problem: Option<Problem>,
    /// What the problem's fix plan asks the player to change, one sentence each.
    pub(crate) fixes: Vec<String>,
    /// What the player does next, under the race step once everyone is in the lobby.
    pub(crate) hint: Option<&'static str>,
    /// The step failed on addons the player adds to the Library ([`super::fix::ADDONS_MISSING`]).
    pub(crate) missing: bool,
    pub(crate) online_check_failed: bool,
}

/// The steps of a module that reports them. The room page draws them as one row ([`super::tracker::Tracker`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StepCard {
    /// Empty once the session ended without a step failing.
    pub(crate) rows: Vec<StepRow>,
}

impl StepCard {
    /// `None` from a module that reports no steps, whose card shows its phase and progress as before. A career
    /// room's card has no race step ([`skips_step`]), its own titles ([`career_step_title`]) and no line about
    /// a LAN lobby ([`keeps_detail`]).
    pub(crate) fn of(state: &SessionState, leaving: bool) -> Option<Self> {
        if state.steps.is_empty() {
            return None;
        }
        let career = is_career(state);
        let failed = state.steps.iter().position(|s| s.state == StepState::Failed);
        let warned = state.steps.iter().any(SessionStep::warns);
        let stray = failed.is_none() && !warned && state.problem.is_some();
        let over = state.phase.is_over();
        let lobby = matches!(state.phase, Phase::InLobby | Phase::Racing);
        let hint = (failed.is_none() && !stray && lobby && !leaving && !over)
            .then(|| lobby_hint(state.host, &state.phase));
        let rows = if over && failed.is_none() {
            Vec::new()
        } else {
            state
                .steps
                .iter()
                .enumerate()
                .filter(|(_, step)| !(career && skips_step(step)))
                .map(|(i, step)| StepRow::of(step, state, failed.is_some_and(|f| i > f), hint, career))
                .collect()
        };
        Some(Self { rows })
    }
}

impl StepRow {
    fn of(
        step: &SessionStep,
        state: &SessionState,
        dimmed: bool,
        hint: Option<&'static str>,
        career: bool,
    ) -> Self {
        let shown = match step.state {
            StepState::Unknown => StepState::Pending,
            known => known,
        };
        let warning = step.warns();
        let problem = match (shown, &step.problem) {
            (StepState::Failed, _) => Some(failure(step, state.problem.as_ref())),
            (_, Some(p)) if warning => Some(Problem {
                text: p.text.clone(),
                retry: false,
                detail: p.detail.clone(),
            }),
            _ => None,
        }
        .map(in_language)
        .map(|mut p| {
            p.detail = p.detail.take().filter(|d| !repeats(d, &p.text));
            p
        });
        let fixes = step
            .problem
            .as_ref()
            .filter(|_| problem.is_some())
            .map(|p| fix_lines(&p.fix_plan))
            .unwrap_or_default();
        let detail = (warning || matches!(shown, StepState::Active | StepState::Failed | StepState::Skipped))
            .then(|| step.detail.as_deref().map(crate::ui::format::capitalised))
            .flatten()
            .filter(|_| !online_check_failed(step) && (!career || keeps_detail(step)))
            .filter(|d| problem.as_ref().is_none_or(|p| !repeats(d, &p.text)))
            .map(wait_in_language);
        Self {
            id: step.id.clone(),
            title: career
                .then(|| career_step_title(&step.id))
                .flatten()
                .map_or_else(|| step_title(&step.id, state.host), str::to_owned),
            state: shown,
            warning,
            detail,
            dimmed,
            problem,
            fixes,
            hint: hint.filter(|_| step.id == "race" && !career),
            online_check_failed: online_check_failed(step),
            missing: shown == StepState::Failed
                && step
                    .problem
                    .as_ref()
                    .is_some_and(|p| p.code == super::fix::ADDONS_MISSING),
        }
    }
}

/// The minutes a room server's answer to too many opened rooms names (`too_many_rooms` in its turn.py).
pub(super) fn room_limit_minutes(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("You opened or joined too many rooms in a short time. Try again in ")?;
    let (minutes, unit) = rest.split_once(' ')?;
    matches!(unit.trim_end_matches('.'), "minute" | "minutes").then_some(())?;
    minutes.parse().ok()
}

/// The room module's sentences for a relay that didn't answer (`relay_text` in its network.rs), in the player's
/// language.
pub(super) fn relay_silent(text: &str) -> Option<&'static str> {
    Some(match text {
        "A program on this PC is blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again." => {
            tr(
                "A program on this PC is blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again.",
            )
        }
        "A program on this PC may be blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again." => {
            tr(
                "A program on this PC may be blocking the connection, for example a VPN, antivirus or firewall. Turn it off and try again.",
            )
        }
        "The relay server didn't answer. A VPN, antivirus, firewall or your network may be blocking it. Turn those off or use another network, then try again." => {
            tr(
                "The relay server didn't answer. A VPN, antivirus, firewall or your network may be blocking it. Turn those off or use another network, then try again.",
            )
        }
        "The relay isn't available right now. Try again in a few minutes." => {
            tr("The relay isn't available right now. Try again in a few minutes.")
        }
        _ => return None,
    })
}

/// The room module's sentences for tracks whose number may not be the same in every game of the room (`warning_text`
/// and `missing_text` in its `track_numbers.rs`), in the player's language; `None` for any other sentence. They are
/// matched by their exact words, so one changed there has to change here, in the locales and in the test on each side
/// that lists them.
pub(super) fn track_numbers(text: &str) -> Option<String> {
    // The ones that say what the host should do come first: the shorter ones would take that for part of the name.
    let known = [
        (
            "{track} may have a different track number on another player's PC. Don't pick it for this room.",
            tr(
                "{track} may have a different track number on another player's PC. Don't pick it for this room.",
            ),
        ),
        (
            "{tracks} may have different track numbers on another player's PC. Don't pick them for this room.",
            tr(
                "{tracks} may have different track numbers on another player's PC. Don't pick them for this room.",
            ),
        ),
        (
            "{track} may have a different track number on the host's PC. Ask the host not to pick it.",
            tr("{track} may have a different track number on the host's PC. Ask the host not to pick it."),
        ),
        (
            "{tracks} may have different track numbers on the host's PC. Ask the host not to pick them.",
            tr("{tracks} may have different track numbers on the host's PC. Ask the host not to pick them."),
        ),
        (
            "{track} may have a different track number on the host's PC. If it is on the calendar, you may not be able to join this career.",
            tr(
                "{track} may have a different track number on the host's PC. If it is on the calendar, you may not be able to join this career.",
            ),
        ),
        (
            "{tracks} may have different track numbers on the host's PC. If one of them is on the calendar, you may not be able to join this career.",
            tr(
                "{tracks} may have different track numbers on the host's PC. If one of them is on the calendar, you may not be able to join this career.",
            ),
        ),
        (
            "{track} may have a different track number on another player's PC. If it is on the calendar, that player may not be able to join this career.",
            tr(
                "{track} may have a different track number on another player's PC. If it is on the calendar, that player may not be able to join this career.",
            ),
        ),
        (
            "{tracks} may have different track numbers on another player's PC. If one of them is on the calendar, that player may not be able to join this career.",
            tr(
                "{tracks} may have different track numbers on another player's PC. If one of them is on the calendar, that player may not be able to join this career.",
            ),
        ),
        (
            "The host's track, {track}, isn't on this PC. The host should pick another track.",
            tr("The host's track, {track}, isn't on this PC. The host should pick another track."),
        ),
        (
            "The host's track isn't on this PC. It is probably {track}. The host should pick another track.",
            tr(
                "The host's track isn't on this PC. It is probably {track}. The host should pick another track.",
            ),
        ),
        (
            "The host's track isn't on this PC. The host should pick another track.",
            tr("The host's track isn't on this PC. The host should pick another track."),
        ),
        (
            "The host's track, {track}, isn't on this PC.",
            tr("The host's track, {track}, isn't on this PC."),
        ),
        (
            "The host's track isn't on this PC. It is probably {track}.",
            tr("The host's track isn't on this PC. It is probably {track}."),
        ),
        (
            "The host's track isn't on this PC.",
            tr("The host's track isn't on this PC."),
        ),
    ];
    known.into_iter().find_map(|(said, translated)| {
        let (start, end) = match said.split_once("{track}") {
            Some(around) => around,
            None => match said.split_once("{tracks}") {
                Some(around) => around,
                None => return (text == said).then(|| translated.to_owned()),
            },
        };
        let named = text.strip_prefix(start)?.strip_suffix(end)?;
        // The module joins the names in English.
        let listed = match named.rsplit_once(" and ") {
            Some((first, last)) => format!("{first}, {last}"),
            None => named.to_owned(),
        };
        Some(translated.replace("{tracks}", &listed).replace("{track}", named))
    })
}

/// The room module's sentences for a game that left the room's lobby (`left_lobby_text` in its progress.rs), in the
/// player's language. The host's says that nobody can join meanwhile.
pub(super) fn left_lobby(text: &str) -> Option<&'static str> {
    Some(match text {
        "F1 25 left the lobby." => tr("F1 25 left the lobby."),
        "F1 25 left the lobby. Nobody can join until you press Retry." => {
            tr("F1 25 left the lobby. Nobody can join until you press Retry.")
        }
        _ => return None,
    })
}

/// A joiner's wait for a host whose game left the lobby (`host_left_lobby_wait` in the room module's progress.rs), in
/// the player's language; every other wait stays as the module says it. The wait may start with a capital by now, so
/// the host's name is taken from its second place.
pub(super) fn wait_in_language(wait: String) -> String {
    let capitalised = crate::ui::format::capitalised;
    let host = wait
        .split_once("'s F1 25 isn't in the lobby. ")
        .and_then(|(start, rest)| {
            let host = rest
                .trim_end_matches('.')
                .strip_suffix(" needs to press Retry in the launcher to open the lobby")?;
            (capitalised(start) == capitalised(host)).then_some(host)
        });
    match host {
        Some(host) => trf!(
            "{host}'s F1 25 isn't in the lobby. {host} needs to press Retry in the launcher.",
            host = host
        ),
        None => wait,
    }
}

/// `problem` with the sentences the launcher knows of the room server and the room module in the player's language.
/// Every other one stays as the module says it.
fn in_language(mut problem: Problem) -> Problem {
    if let Some(minutes) = room_limit_minutes(&problem.text) {
        problem.text = trn(
            minutes,
            "You opened or joined too many rooms in a short time. Try again in {count} minute.",
            "You opened or joined too many rooms in a short time. Try again in {count} minutes.",
        );
    } else if let Some(text) = relay_silent(&problem.text) {
        problem.text = text.into();
    } else if let Some(text) = track_numbers(&problem.text) {
        problem.text = text;
    } else if let Some(text) = left_lobby(&problem.text) {
        problem.text = text.into();
    }
    problem
}

/// Whether `detail` says the same as `text`, ignoring case and a closing full stop.
pub(crate) fn repeats(detail: &str, text: &str) -> bool {
    let plain = |s: &str| s.trim().trim_end_matches('.').trim_end().to_lowercase();
    plain(detail) == plain(text)
}

/// The room page's subtitle once the session is over, in place of the room's live details: whether the room
/// `opened` for this player, and whether they host it.
pub(crate) fn closed_subtitle(opened: bool, host: bool) -> &'static str {
    match (opened, host) {
        (true, _) => tr("Room closed"),
        (false, true) => tr("The room didn't open"),
        (false, false) => tr("You didn't join the room"),
    }
}

/// What the room page says once the session is over while F1 25 is still `starting`.
pub(crate) fn game_after_room(over: bool, starting: bool) -> Option<&'static str> {
    (over && starting).then(|| tr("F1 25 keeps starting without the room."))
}

/// What a fix plan asks the player to change to match the host, one sentence per step.
pub(crate) fn fix_lines(plan: &[FixStep]) -> Vec<String> {
    plan.iter()
        .map(|fix| match fix {
            FixStep::Install { name, version, .. } => trf!(
                "Install {name} {version} from the Addon Browser",
                name = name,
                version = version
            ),
            FixStep::Disable { name, .. } => trf!("Turn off {name}", name = name),
            FixStep::SetOption {
                addon,
                option,
                value: Some(value),
            } => trf!(
                "Set {option} in {addon} to {value}",
                option = option,
                addon = addon,
                value = value.as_str().map_or_else(|| value.to_string(), str::to_owned)
            ),
            FixStep::SetOption { addon, option, .. } => trf!(
                "Set {option} in {addon} back to its default",
                option = option,
                addon = addon
            ),
            FixStep::Reorder { .. } => tr("Put your addons in the host's load order").to_owned(),
            FixStep::Manual { line } => line.clone(),
        })
        .collect()
}

// This code also occurs on the latest launcher. Keep the technical detail in the log bundle.
fn online_check_failed(step: &SessionStep) -> bool {
    step.id == "game"
        && step.state == StepState::Failed
        && step
            .problem
            .as_ref()
            .is_some_and(|p| p.code == "hook_missing_privilege")
}

/// A failed step's problem as the card's problem buttons read it: whether trying again helps comes from the step,
/// else from the session's problem.
fn failure(step: &SessionStep, session: Option<&Problem>) -> Problem {
    if online_check_failed(step) {
        return Problem {
            text: tr("F1 25 couldn't complete the online checks for this room.").to_owned(),
            detail: Some(tr("Send logs before leaving so we can check why startup failed.").to_owned()),
            retry: false,
        };
    }
    let retry = |p: Option<bool>| p.or(session.map(|s| s.retry)).unwrap_or(false);
    match &step.problem {
        Some(p) => Problem {
            text: p.text.clone(),
            retry: retry(p.retry),
            detail: p.detail.clone(),
        },
        None => session.cloned().unwrap_or_else(|| Problem {
            text: tr("This step didn't finish.").to_owned(),
            retry: false,
            detail: None,
        }),
    }
}

/// F1 25 closing while the player is in a room that started it leaves the room: `seen` is that the room's
/// game has been running, `busy` that a launch, build or restore is still going.
pub(crate) fn exit_leaves(seen: bool, running: bool, busy: bool) -> bool {
    seen && !running && !busy
}

/// How long a host whose launcher started again waits to be back in their room.
pub(super) const RETURN_WAIT: Duration = Duration::from_secs(60);

/// Whether a host whose launcher started again gives up on their room: the server closed it meanwhile, or it
/// didn't answer in time. Any other refusal stays on the room's page with its reason.
pub(super) fn return_failed(state: &SessionState, waited: Duration) -> bool {
    if state.room.is_some() {
        return false;
    }
    let gone = state
        .steps
        .iter()
        .filter_map(|s| s.problem.as_ref())
        .any(|p| p.code == "room_not_found");
    gone || (waited > RETURN_WAIT && !state.phase.is_over())
}

/// `start`, as a host's return when it joins a listed room that the account `me` hosts: its launcher crashed, and the
/// room waits.
pub(super) fn own_room(start: Start, me: Option<&str>, rooms: &[RoomSummary]) -> Start {
    match start {
        Start::Join(code)
            if rooms
                .iter()
                .any(|r| r.code.eq_ignore_ascii_case(&code) && Some(r.host.id.as_str()) == me) =>
        {
            Start::Return(code)
        }
        start => start,
    }
}

/// The restart dialog's button: what pressing it does.
pub(super) fn restart_ok_text(start: &Start) -> &'static str {
    match start {
        Start::Create(_) => tr("Create room and join"),
        Start::Join(_) | Start::Return(_) => tr("Join room"),
    }
}

/// Whether the room leaves once its game exited: only with a session that reports no steps. One that does fails
/// its `game` step and waits there for Retry, which starts the game again, or Leave.
pub(crate) fn leaves_on_exit(state: Option<&SessionState>) -> bool {
    state.is_none_or(|s| s.steps.is_empty())
}

/// The longest room name the room server accepts, in characters after trimming.
pub(crate) const ROOM_NAME_MAX: usize = 40;

/// A room name made of the player's name by `make`, kept within [`ROOM_NAME_MAX`]: the player's name is cut short
/// and ends in "…" when it has to be, and `fallback` stands in when even that doesn't fit or there is no name.
pub(crate) fn fit_room_name(
    name: &str,
    make: impl Fn(&str) -> String,
    fallback: impl FnOnce() -> String,
) -> String {
    let name = name.trim();
    if name.is_empty() {
        return fallback();
    }
    let fits = |s: &str| s.chars().count() <= ROOM_NAME_MAX;
    let whole = make(name);
    if fits(&whole) {
        return whole;
    }
    let kept = name.chars().count().min(ROOM_NAME_MAX);
    (1..kept)
        .rev()
        .map(|n| {
            let head: String = name.chars().take(n).collect();
            format!("{}…", head.trim_end())
        })
        .map(|short| make(&short))
        .find(|made| fits(made))
        .unwrap_or_else(fallback)
}

/// The name the create form starts with: the player's room, or "Your room" while the player's name isn't known.
/// In English in every language, as the room server gets it and every player sees it.
pub(crate) fn default_room_name(player: Option<&str>) -> String {
    let nameless = || "Your room".to_owned();
    player.map_or_else(nameless, |name| {
        fit_room_name(name, |n| format!("{n}'s room"), nameless)
    })
}

pub(crate) fn exit_notice(host: bool) -> &'static str {
    if host {
        tr("F1 25 closed, so your room closed.")
    } else {
        tr("F1 25 closed, so you left the room.")
    }
}

/// What the page shows in place of its list while the session module isn't loaded: the sentence the last
/// load failed with, kept while another load runs, gone once one succeeds.
pub(crate) fn refusal(shown: Option<String>, loaded: bool, failed: Option<String>) -> Option<String> {
    if loaded {
        return None;
    }
    failed.or(shown)
}

/// How far the download is that a rooms page waits for.
pub(crate) fn downloading(at: swofty_core::online::modules::Progress) -> String {
    let (done, size) = at.megabytes();
    trf!("Downloading {amount}", amount = format!("{done} / {size} MB"))
}

/// Why a module isn't there, as the player reads it: what to do when the system refused to load its file, else
/// the reason as it is.
pub(crate) fn module_why(e: &Unavailable) -> String {
    let Some(fault) = &e.fault else {
        return e.why.clone();
    };
    let path = fault.file.to_string_lossy();
    let name = file_name(&path);
    let Some(code) = fault.code else {
        return match fault.smart_app_control {
            true => trf!(
                "Windows didn't load {name}. Smart App Control is on and may be the reason. Send your logs if it stays.",
                name = name
            ),
            false => e.why.clone(),
        };
    };
    match Blocks::from_code(code) {
        Some(Blocks::AppControl) if fault.smart_app_control => smart_app_control_text(name, code),
        _ => load_refused(&fault.file, code),
    }
}

/// What the log keeps of a module that didn't load: no path, which can hold the Windows user name.
pub(crate) fn module_log(e: &Unavailable) -> String {
    let Some(fault) = &e.fault else {
        return e.why.clone();
    };
    let path = fault.file.to_string_lossy();
    let code = fault
        .code
        .map_or_else(|| "unknown".to_owned(), |code| code.to_string());
    [
        "the module didn't load: ",
        file_name(&path),
        " (error ",
        &code,
        ")",
    ]
    .concat()
}

fn smart_app_control_text(name: &str, code: i32) -> String {
    trf!(
        "Smart App Control blocked {name} (error {code}). Swofty's programs aren't code-signed, and Smart App Control can't make an exception for one app. To use Swofty, turn Smart App Control off in Windows Security > App & browser control > Smart App Control settings. Windows may not let you switch it back on without a reset.",
        name = name,
        code = code
    )
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn load_refused(file: &Path, code: i32) -> String {
    let path = file.to_string_lossy();
    let name = file_name(&path);
    match Blocks::from_code(code) {
        Some(Blocks::SmartAppControl) => smart_app_control_text(name, code),
        Some(Blocks::AppControl) => trf!(
            "Smart App Control or an app control policy blocked {name} (error {code}). Swofty's programs aren't code-signed, and Smart App Control can't make an exception for one app. Turn Smart App Control off in Windows Security > App & browser control > Smart App Control settings. Windows may not let you switch it back on without a reset. If it is already off, an app control policy set by whoever manages this PC blocked it.",
            name = name,
            code = code
        ),
        Some(Blocks::Policy) => trf!(
            "A Windows policy on this PC blocked {name} (error {code}). Swofty's programs aren't code-signed, and this policy only lets approved programs run. Whoever manages this PC can allow Swofty Launcher's folder.",
            name = name,
            code = code
        ),
        Some(Blocks::Antivirus) => trf!(
            "An antivirus blocked {name} as a threat (error {code}). Restore it from your antivirus's protection history, then try again.",
            name = name,
            code = code
        ),
        Some(Blocks::AccessDenied) => trf!(
            "Windows denied access to {name} (error {code}). An antivirus or Windows Controlled folder access most likely blocked it. Allow Swofty Launcher there, then try again.",
            name = name,
            code = code
        ),
        None if code == 126 => trf!(
            "Windows couldn't load {name} (error {code}): a file it needs is missing. Restart Swofty Launcher, and send your logs if it stays.",
            name = name,
            code = code
        ),
        None if code == 193 => trf!(
            "Windows couldn't load {name} (error {code}): the file is damaged or is the wrong kind of file. Restart Swofty Launcher, and send your logs if it stays.",
            name = name,
            code = code
        ),
        None => trf!(
            "Windows couldn't load {name} (error {code}). Restart Swofty Launcher, and send your logs if it stays.",
            name = name,
            code = code
        ),
    }
}

pub(crate) fn refusal_text(why: &str) -> String {
    trf!("Online sessions aren't available: {why}", why = why)
}

/// One member's state as the room lists it: what their game is doing. Only a game in the lobby counts as joined.
pub(crate) fn member_word(m: &MemberState) -> (&'static str, Tone) {
    if !m.connected {
        return (tr("Disconnected"), Tone::Blocked);
    }
    if m.frozen {
        return (tr("Game seems to have frozen"), Tone::Blocked);
    }
    match m.stage {
        Some(MemberStage::InLobby) => (tr("In the lobby"), Tone::Good),
        Some(MemberStage::Loading) => (tr("Loading"), Tone::Working),
        Some(MemberStage::Starting) => (tr("Starting the game"), Tone::Working),
        None => (tr("Joining\u{2026}"), Tone::Working),
    }
}

/// Which other players' games have frozen, so the room doesn't wait for them in silence.
pub(crate) fn frozen_members(state: &SessionState) -> Option<String> {
    let lines: Vec<String> = state
        .members
        .iter()
        .filter(|m| !m.me && m.connected && m.frozen)
        .map(|m| trf!("{name}'s game seems to have frozen", name = m.name))
        .collect();
    (!lines.is_empty() && !state.phase.is_over()).then(|| lines.join(" · "))
}

/// What gets this player a newer version of the room's software.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum OwnFix {
    Restart,
    UpdateLauncher,
    /// A restart does if the download that failed at this start works then.
    RestartMayHelp,
    /// Nothing does, or the server hasn't clearly said so.
    #[default]
    Nothing,
}

impl OwnFix {
    /// A newer launcher comes first: the server offers this one only the modules it can load.
    pub(crate) fn of(newer_launcher: bool, newer_module: Newer) -> Self {
        match newer_module {
            _ if newer_launcher => Self::UpdateLauncher,
            Newer::Yes => Self::Restart,
            Newer::Missed => Self::RestartMayHelp,
            Newer::No | Newer::Unasked | Newer::Unknown => Self::Nothing,
        }
    }
}

/// Says that the server has newer room software than this launcher loaded, when a restart gets it. `later`: a game or a
/// room would be lost by a restart now.
pub(crate) fn newer_line(own: OwnFix, later: bool) -> Option<&'static str> {
    (own == OwnFix::Restart).then(|| match later {
        true => tr("Newer room software is out. Restart the launcher after this session to get it."),
        false => tr("Newer room software is out. Restart the launcher to get it."),
    })
}

/// Says which players, `(name, me)`, run an older version of the room's software than someone else in it, or, when nobody
/// does, that the server has a newer one ([`newer_line`]). `ends_room`: a launcher that restarts loses its place in the
/// session, so the advice is for afterwards.
pub(crate) fn older_line<'a>(
    older: impl IntoIterator<Item = (&'a str, bool)>,
    own: OwnFix,
    ends_room: bool,
) -> Option<String> {
    let older: Vec<(&str, bool)> = older.into_iter().collect();
    if older.iter().any(|(_, me)| *me) {
        let line = match own {
            OwnFix::Restart if ends_room => Some(tr(
                "Your room software is older than another player's. Restart the launcher after this session to update it.",
            )),
            OwnFix::UpdateLauncher if ends_room => Some(tr(
                "Your room software is older than another player's. Update the launcher after this session.",
            )),
            OwnFix::Restart => Some(tr(
                "Your room software is older than another player's. Restart the launcher to update it.",
            )),
            OwnFix::UpdateLauncher => Some(tr(
                "Your room software is older than another player's. Update the launcher.",
            )),
            OwnFix::RestartMayHelp if ends_room => Some(tr(
                "Your room software is older than another player's. Restarting the launcher after this session may help.",
            )),
            OwnFix::RestartMayHelp => Some(tr(
                "Your room software is older than another player's. Restarting the launcher may help.",
            )),
            OwnFix::Nothing => None,
        };
        if let Some(line) = line {
            return Some(line.to_owned());
        }
    }
    let names: Vec<&str> = older
        .iter()
        .filter(|(_, me)| !me)
        .map(|(name, _)| *name)
        .collect();
    if names.is_empty() {
        return newer_line(own, ends_room).map(str::to_owned);
    }
    let names = names.join(", ");
    Some(match ends_room {
        true => trf!(
            "Older room software: {names}. Restarting or updating their launcher after this session may help.",
            names = names
        ),
        false => trf!(
            "Older room software: {names}. Restarting or updating their launcher may help.",
            names = names
        ),
    })
}

/// The smoothed round trip to a connected member other than this player, through the relay, in whole
/// milliseconds; `None` until their bridge answered an ask.
pub(crate) fn round_trip_ms(m: &MemberState) -> Option<u32> {
    if m.me || !m.connected {
        return None;
    }
    let rtt = m.traffic?.rtt?;
    Some(rtt.smoothed_us.saturating_add(500) / 1000)
}

/// A member's word when the host picked the F1 2026 cars and their game says it doesn't have that content.
pub(crate) fn content_word(content: &RoomContent, m: &MemberState) -> Option<(&'static str, Tone)> {
    (m.connected && content.needs_f1_2026() && content.owns_f1_2026.get(&m.id) == Some(&false))
        .then_some((tr("No F1 2026 content"), Tone::Blocked))
}

/// This player's row for the host's F1 2026 cars: whether their game has the content, `None` until the host
/// picked them.
pub(crate) fn content_check(state: &SessionState) -> Option<(Option<bool>, &'static str)> {
    if !state.content.needs_f1_2026() {
        return None;
    }
    let me = state.members.iter().find(|m| m.me)?;
    let owns = state.content.owns_f1_2026.get(&me.id).copied();
    Some((
        owns,
        match owns {
            Some(true) => tr("You have the F1 2026 content"),
            Some(false) => tr("Your copy of F1 25 doesn't have the F1 2026 content"),
            None => tr("F1 25 hasn't said yet whether you have it"),
        },
    ))
}

pub(crate) fn joined(state: &SessionState) -> usize {
    state
        .members
        .iter()
        .filter(|m| m.connected && m.stage == Some(MemberStage::InLobby))
        .count()
}

/// A room form or the leave screen covers the page. Leave the banner out until both close.
pub(crate) fn shows_ad(form_open: bool, outro_open: bool) -> bool {
    !form_open && !outro_open
}

/// What the Multiplayer page shows: the room this launcher is in, or the list of open rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoomFocus {
    InRoom,
    List,
}

/// `away` is a player in a room who stepped out to the list; the room keeps running and the list links back to it.
pub(crate) fn room_focus(in_room: bool, away: bool) -> RoomFocus {
    if in_room && !away {
        RoomFocus::InRoom
    } else {
        RoomFocus::List
    }
}

/// The room the Multiplayer page's create popup asks for: a race room. The popup has no room mode to choose; a
/// co-op room is opened from the Co-op page.
pub(crate) fn race_settings(name: String, public: bool, max: u8) -> RoomSettings {
    RoomSettings {
        name: Some(name),
        public,
        max_members: max,
        ..RoomSettings::default()
    }
}

/// Whether the room this launcher is in, or is opening, is a co-op room: what the `room` says once there is
/// one, and until then whether the player asked for it on the Co-op page.
pub(crate) fn is_coop_room(room: Option<&RoomInfo>, from_coop: bool) -> bool {
    room.map_or(from_coop, RoomInfo::is_career)
}

/// What asking to join a room by its code does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JoinAnswer {
    Joins,
    /// It is the room this launcher is in, so its page shows.
    Shows,
    /// The launcher has another room, and this line says what to do about it.
    Says(&'static str),
}

/// The room this launcher has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoomHeld {
    None,
    Opening,
    In,
    /// It ended or didn't open, and its page still says so.
    Over,
    Leaving,
}

impl RoomHeld {
    /// Whether another room can be opened: there is none, or it is over and is left for the other.
    pub(crate) fn makes_way(self) -> bool {
        matches!(self, Self::None | Self::Over)
    }
}

/// The room of a launcher that is `busy` with one: being left (`leaving`), not begun yet (`starting`), or as its
/// session's `state` says.
pub(crate) fn room_held(busy: bool, leaving: bool, starting: bool, state: Option<&SessionState>) -> RoomHeld {
    match state {
        _ if !busy => RoomHeld::None,
        _ if leaving => RoomHeld::Leaving,
        _ if starting => RoomHeld::Opening,
        Some(s) if s.phase.is_over() => RoomHeld::Over,
        Some(s) if s.room.is_some() => RoomHeld::In,
        _ => RoomHeld::Opening,
    }
}

/// What asking to join a room does while the launcher has `held`, which is the asked room itself when `own`.
pub(crate) fn join_answer(own: bool, held: RoomHeld) -> JoinAnswer {
    match held {
        RoomHeld::Leaving => JoinAnswer::Says(tr("Leaving the room…")),
        RoomHeld::Over => JoinAnswer::Joins,
        _ if own => JoinAnswer::Shows,
        RoomHeld::None => JoinAnswer::Joins,
        RoomHeld::Opening => {
            JoinAnswer::Says(tr("A room is already opening. Wait a moment, then join again."))
        }
        RoomHeld::In => JoinAnswer::Says(tr("Leave your room first, then join this one.")),
    }
}

/// How long the next room waits for the one that is over to be left.
const CHANGE_WAIT: Duration = Duration::from_secs(15);

/// What the change from a room that is over to the next one does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChangeStep {
    Wait,
    Open,
    /// An F1 25 runs that the player hasn't been asked about.
    Ask,
    /// Leaving takes too long, which the player is told.
    Late,
    /// The player opened another room meanwhile.
    Drop,
}

/// Whether an F1 25 runs that isn't one of those the player `agreed` to close.
pub(crate) fn game_unasked(running: &[u32], agreed: &[u32]) -> bool {
    running.iter().any(|pid| !agreed.contains(pid))
}

/// The change's step with `held` as the launcher's room, `waited` after it began to leave the one that is over.
/// `unasked` is an F1 25 that the next room would close without a yes ([`game_unasked`]).
pub(crate) fn change_step(held: RoomHeld, waited: Duration, unasked: bool) -> ChangeStep {
    match held {
        RoomHeld::None if unasked => ChangeStep::Ask,
        RoomHeld::None => ChangeStep::Open,
        RoomHeld::Leaving if waited < CHANGE_WAIT => ChangeStep::Wait,
        RoomHeld::Leaving => ChangeStep::Late,
        _ => ChangeStep::Drop,
    }
}

/// Where the player goes when the Online page their room lives under changes from `was` to `home` while they
/// look at the room on `page`: to its new page. Nowhere when they stepped out of the room (`away`) or are on
/// another page.
pub(crate) fn followed(was: Option<Page>, home: Option<Page>, page: Page, away: bool) -> Option<Page> {
    match (was, home) {
        (Some(was), Some(home)) if was != home && page == was && !away => Some(home),
        _ => None,
    }
}

/// Where a player on `page` goes when the session or access to the rooms or to Co-op is given or taken away
/// (`signed_in`, `access` are what the account has now): with the room they were looking at there to the page it
/// lives under now (`was` and `home` are its page before and after), else nowhere from a page that is still
/// theirs, and from one that went with the access to Time Trial, or Home once signed out.
pub(crate) fn after_access_change(
    (signed_in, access): (bool, bool),
    page: Page,
    (was, home): (Option<Page>, Option<Page>),
    away: bool,
) -> Page {
    let allowed = |page: Page| after_access(signed_in, access, page);
    followed(was, home, page, away).map_or_else(|| allowed(page), allowed)
}

/// The strip over a page's list while this launcher is in a room: its headline and what its button says. On the
/// page the room lives under (`home`) it names the `room`; on the other one it says which page has it.
pub(crate) fn strip_words(here: Page, home: Page, room: &str) -> (String, &'static str) {
    match home {
        home if home == here => (trf!("You're in {room}", room = room), tr("Open room")),
        Page::Coop => (tr("You're in a Co-op room").to_owned(), tr("Open Co-op")),
        _ => (
            tr("You're in a Multiplayer room").to_owned(),
            tr("Open Multiplayer"),
        ),
    }
}

/// What moving to another page leaves of the rooms popup and of the error under it. A popup nothing was asked
/// of closes. One whose room is still being opened (`starting`) stays, and so does the reason a room didn't
/// open, with its popup: the player who comes back sees how it ended, wherever they were when it did.
pub(crate) fn kept_form<D>(
    dialog: Option<D>,
    error: Option<String>,
    starting: bool,
) -> (Option<D>, Option<String>) {
    let asked = starting || error.is_some();
    (dialog.filter(|_| asked), error)
}

/// Whether the Online page `here` shows the rooms popup and the reason a room didn't open. Once a room was asked
/// for (`asked`: it is being opened, or it didn't open), both belong to the page that asked, which `from_coop`
/// says is the Co-op page, and the other page shows neither: it asked for nothing. A popup nothing was asked of
/// is on the page that opened it, the only one it lives on ([`kept_form`]).
pub(crate) fn form_on(here: Page, from_coop: bool, asked: bool) -> bool {
    !asked || (here == Page::Coop) == from_coop
}

/// What the button that leaves a room that is over says, on the page the room lives under (`home`).
pub(crate) fn back_word(home: Page) -> &'static str {
    match home {
        Page::Coop => tr("Back to Co-op"),
        _ => tr("Back to rooms"),
    }
}

#[derive(Clone)]
pub(super) enum Start {
    Create(RoomSettings),
    Join(String),
    /// The player hosts the room with this code already, and the launcher started again.
    Return(String),
}

/// What a start is waiting on, as the page's busy state names it: "create", or the code of the room it goes to.
pub(super) fn starting(start: &Start) -> String {
    match start {
        Start::Create(_) => "create".into(),
        Start::Join(code) | Start::Return(code) => code.clone(),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RoomFilter {
    #[default]
    All,
    WithFriends,
    Ready,
}

#[cfg(test)]
mod module_tests {
    use super::{module_log, module_why};
    use swofty_core::online::modules::Unavailable;
    use swofty_core::online::modules::library::Fault;

    const FILE: &str = r"C:\Users\Someone\AppData\Local\Swofty\modules\mp.dll";

    fn refused(code: Option<i32>, smart_app_control: bool) -> Unavailable {
        Unavailable {
            fault: Some(Fault {
                file: FILE.into(),
                code,
                smart_app_control,
            }),
            ..Unavailable::from("module mp: couldn't be loaded")
        }
    }

    #[test]
    fn smart_app_control_is_named_as_the_cause_only_for_a_policy_block() {
        for code in [4551, 577, 4556, 4557, 4558, 4559, 4580, 4581, 4582] {
            let text = module_why(&refused(Some(code), true));
            assert!(
                text.starts_with("Smart App Control blocked mp.dll"),
                "{code}: {text}"
            );
            assert!(text.contains("exception for one app"), "{code}: {text}");
            assert!(
                text.contains("may not let you switch it back on"),
                "{code}: {text}"
            );
        }
        for (code, start) in [
            (
                126,
                "Windows couldn't load mp.dll (error 126): a file it needs is missing.",
            ),
            (
                193,
                "Windows couldn't load mp.dll (error 193): the file is damaged",
            ),
            (225, "An antivirus blocked mp.dll as a threat (error 225)."),
        ] {
            let text = module_why(&refused(Some(code), true));
            assert!(text.starts_with(start), "{code}: {text}");
            assert!(!text.contains("Smart App Control"), "{code}: {text}");
        }
        let text = module_why(&refused(None, true));
        assert!(
            text.contains("may be the reason") && !text.contains("turn"),
            "{text}"
        );
        let plain = Unavailable::from("the server was busy");
        assert_eq!(module_why(&plain), "the server was busy");
    }

    #[test]
    fn a_refused_module_says_what_to_do_by_the_error_number() {
        for (code, holds) in [
            (4556, "turn Smart App Control off"),
            (4551, "If it is already off"),
            (1260, "can allow Swofty Launcher's folder"),
            (5, "Controlled folder access"),
            (1114, "Windows couldn't load mp.dll (error 1114). "),
        ] {
            let text = module_why(&refused(Some(code), false));
            assert!(text.contains(holds), "{code}: {text}");
        }
    }

    #[test]
    fn neither_the_log_nor_the_message_holds_the_module_folder() {
        for code in [
            None,
            Some(5),
            Some(126),
            Some(225),
            Some(1260),
            Some(4551),
            Some(4556),
        ] {
            for smart_app_control in [false, true] {
                let failed = refused(code, smart_app_control);
                for text in [module_log(&failed), module_why(&failed)] {
                    assert!(!text.contains("Someone") && !text.contains("AppData"), "{text}");
                }
            }
        }
        assert_eq!(
            module_log(&refused(Some(225), false)),
            "the module didn't load: mp.dll (error 225)"
        );
    }
}
