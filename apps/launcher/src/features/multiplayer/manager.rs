//! F1 Manager 2024's Multiplayer section: rooms that play one career their players share, run by the
//! `mp-f1m-launcher` module the core's `games::f1_manager_24::multiplayer` hosts. While this launcher is in a room
//! and signed in, the module's watcher keeps the room's websocket open and syncs; while the game the launcher started
//! for the room runs, the module's bridge serves the in-game page.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::multiplayer::{
    self as mp, AddonAt, Client, GAME, Here, Link, Listed, LivePage, Look, MissingAddon, Plays, Refusal,
    Room,
    switch::{self, Moved, Signed},
};
use swofty_core::games::f1_manager_24::saves;
use swofty_core::online::server::sign_in::Session;
use swofty_core::online::server::usage;
use swofty_core::platform::process::own_cpu;
use swofty_i18n::{tr, trf};

use super::asking::{Asking, Heard};
use super::manager_start::{
    LAUNCHER_WAIT, NotStarted, fault_text, name_ue4ss, refused_start, wait_for_launchers,
};
use super::model::{OwnFix, module_log, module_why, newer_line, older_line};
use crate::app::app_log::{note, ui_step};
use crate::features::social::presence::RoomNow;
use crate::shell::notices::{Notification, post};
use crate::shell::{Page, Shell};

/// How often the open rooms are read again while the page shows them.
const ROOMS_EVERY: Duration = Duration::from_secs(20);
/// How long a watcher that couldn't be set up waits before it is tried again.
const ARM_RETRY: Duration = Duration::from_secs(30);
/// How often Play looks whether the launcher it waits for has answered.
const LAUNCHER_LOOK: Duration = Duration::from_secs(1);
/// How long a game an earlier launcher left open waits before it is tried again.
const ATTACH_RETRY: Duration = Duration::from_secs(5);
const STAYS_OUT: &str =
    "multiplayer: F1 Manager 2024: another launcher on this PC runs the room's game; staying out of the room";
/// How often this PC is looked at for another launcher while the room is open elsewhere.
const OTHER_EVERY: Duration = Duration::from_secs(10);
/// How often the launcher's own CPU time goes into the log while it is in a room.
const LOAD_EVERY: Duration = Duration::from_secs(60);
/// The most players a room seats: the ten Formula 1 teams.
pub(crate) const SEATS: u32 = 10;

/// Who may use the section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    SignedOut,
    /// The server said this account has no F1 Manager 2024 multiplayer.
    Denied,
    Open,
}

/// Who may use the section: signed in, and not refused by the server's `multiplayer_allowed_games` (`allowed`). A
/// server that doesn't say lets the player in, and its refusal of a call decides.
pub(crate) fn access(signed_in: bool, allowed: Option<bool>) -> Access {
    match (signed_in, allowed) {
        (false, _) => Access::SignedOut,
        (true, Some(false)) => Access::Denied,
        (true, _) => Access::Open,
    }
}

/// How a line about a player or the room reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mood {
    Good,
    Waiting,
    Muted,
}

/// What the page shows of the room this launcher is in, read again each second.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct View {
    pub(crate) room: Option<Room>,
    pub(crate) link: Option<Link>,
    /// Why there is no connection, as the module names it.
    pub(crate) link_code: Option<String>,
    /// Where the room is open when this launcher doesn't have it.
    pub(super) other: Option<Other>,
    /// Whether each player's launcher is connected to the room, by account id.
    pub(crate) online: BTreeMap<String, bool>,
    /// The players whose module is older than another player's, by account id.
    pub(crate) outdated: Vec<String>,
    /// What gets this player a newer module.
    pub(crate) own_fix: OwnFix,
    /// F1 Manager 2024 runs on this PC, or is starting.
    pub(crate) running: bool,
    /// The live room's state for this player, while a live session runs.
    pub(crate) live: Option<LivePage>,
    /// The room's career replaced a save of the player's own.
    pub(crate) replaced: bool,
}

impl View {
    /// A restarted launcher should take a running game and the room up again, but a race is too much to try it on.
    fn playing(&self) -> bool {
        let race = self.live.as_ref().and_then(|l| l.race.as_ref());
        self.running || race.is_some_and(|r| r.session.is_some())
    }

    /// Whether the room closed or let this player go. A connection that is tried again or that another launcher has
    /// now isn't that.
    pub(super) fn closed(&self) -> bool {
        matches!(self.link, Some(Link::Closed(_))) && self.other.is_none()
    }

    /// The room this launcher is in, while it can be played, invited to and talked in. A closed one stays in `room`
    /// for its career.
    pub(crate) fn open_room(&self) -> Option<&Room> {
        self.room.as_ref().filter(|_| !self.closed())
    }

    /// The line about this launcher's connection to the room.
    pub(super) fn connection(&self) -> Option<(String, Mood)> {
        match self.other {
            Some(other) => Some((other.line().to_owned(), Mood::Waiting)),
            None => self.link.as_ref().and_then(link_line),
        }
    }

    /// Says which connected players run an older version of the room's software, or that the server has a newer one.
    pub(crate) fn older_line(&self) -> Option<String> {
        let Some(room) = self.room.as_ref() else {
            return newer_line(self.own_fix, self.running).map(str::to_owned);
        };
        let me = self.outdated.contains(&room.user).then_some(("", true));
        let others = room.members.iter().filter(|m| {
            m.user != room.user && self.outdated.contains(&m.user) && self.online.get(&m.user) == Some(&true)
        });
        older_line(
            me.into_iter().chain(others.map(|m| (m.name.as_str(), false))),
            self.own_fix,
            self.playing(),
        )
    }
}

/// What the page is doing off the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Work {
    Create,
    Look,
    Join,
    Leave,
    Reopen,
    Rejoin,
    BringHere,
    GetAddons,
    UpdateAddons,
    Advance,
    OpenCareer,
    DropCareer,
    Choose,
    PutBack,
    DaysInPlace,
    FreeTeam,
}

/// The popup over the page.
#[derive(Debug, Clone)]
pub(crate) enum Dialog {
    Create(Create),
    /// Joining by invite code: the code typed, then the room looked at for the team pick.
    Join(Join),
    /// The host's room closed: a player types the host's new code.
    Rejoin,
    /// A friend's room, by its code, while this launcher is in another one: whether to leave that.
    Switch(String),
    /// The save the host picked of the two in [`mp::SaveChoice`], by that choice's checksum, before it counts.
    Choose(mp::Keep, String),
}

/// What joining a friend's room does first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FromInvite {
    /// This launcher is in no room.
    Look,
    /// It is in that room.
    Here,
    /// It was a player in a room that closed, so that is let go of.
    Switch,
    /// Its own room is open, its game runs or it hosts the room, so the player says whether to leave.
    Ask,
}

/// What the player is told before leaving the room they are in for another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaving {
    /// The host of a closed room may have days the server doesn't have, and it takes them only once the room is open
    /// again. The launcher can't tell whether there are any.
    Unsaved,
    /// The host's room has no connection now, so it may have such days too. It may still be open, and opening it again
    /// would put everyone else out.
    Unsure,
    /// The host's open room closes for everyone.
    Closes,
    /// A player leaves a room.
    Leaves,
}

pub(crate) fn leaving(host: bool, link: Option<&Link>) -> Leaving {
    match (host, link) {
        (true, Some(Link::Live)) => Leaving::Closes,
        (true, Some(Link::Closed(_))) => Leaving::Unsaved,
        (true, _) => Leaving::Unsure,
        (false, _) => Leaving::Leaves,
    }
}

/// What joining the room `code` does first while this launcher is in `room`, whose connection is `link`. A room that
/// isn't known to have closed counts as open, and a host is always asked ([`Leaving::Unsaved`]).
pub(crate) fn from_invite(room: Option<&Room>, link: Option<&Link>, running: bool, code: &str) -> FromInvite {
    match room {
        None => FromInvite::Look,
        Some(r) if r.code == code => FromInvite::Here,
        Some(r) if matches!(link, Some(Link::Closed(_))) && !running && !r.host => FromInvite::Switch,
        Some(_) => FromInvite::Ask,
    }
}

pub(crate) use super::manager_born::{Create, Pending};
use super::manager_other::{self, Other, Seen};

/// The room moved to with the addons it still needs, and the save that was kept from the room left.
type Switched = (Moved, Vec<MissingAddon>, Option<mp::KeptSave>);

#[derive(Debug, Clone, Default)]
pub(crate) struct Join {
    pub(crate) look: Option<Look>,
    pub(crate) team: Option<i64>,
    /// The room's addons this computer still needs, as the module read them with the look.
    pub(crate) addons: Vec<MissingAddon>,
    /// The room couldn't be looked at again after its addons came.
    pub(super) asked_again: bool,
}

impl Join {
    /// A player who had a team in the career finds it picked, and may pick another free one.
    pub(super) fn took(&mut self, look: Look, addons: Vec<MissingAddon>) {
        self.team = look.mine;
        self.addons = addons;
        self.look = Some(look);
    }
}

/// Whether the host can free the team of `member`: they are away and have one, and the module takes it.
pub(crate) fn can_free_team(room: &Room, member: &mp::Member) -> bool {
    room.host && room.keeps_teams && member.away && !member.host && member.team.is_some()
}

/// The player `asked` about whose team to free, while the room still lets the host free it: the question goes once they
/// are back, and doesn't return by itself when they leave again.
pub(crate) fn still_asked(asked: Option<String>, room: Option<&Room>) -> Option<String> {
    let room = room?;
    asked.filter(|user| {
        room.members
            .iter()
            .any(|m| m.user == *user && can_free_team(room, m))
    })
}

pub(crate) struct ManagerRooms {
    /// The player whose team the host is being asked about before it is freed.
    pub(super) freeing: Option<String>,
    /// The sign-in the module's room watcher runs with, while this launcher is in a room.
    watching: Option<String>,
    arming: bool,
    pub(super) arm_failed: Option<Instant>,
    /// This launcher stays out of the room because another one on this PC runs its game, or did and is still open.
    pub(super) held: Option<Other>,
    /// When this PC was last looked at for another launcher, and what there was.
    other_launcher: Option<(Instant, Seen)>,
    /// The code of the room that couldn't be brought back to this launcher: it has to be opened again.
    pub(super) not_back: Option<String>,
    /// Whether the room's game may still be open from an earlier launcher: looked for once the watcher runs, until
    /// there is an answer.
    attach_due: bool,
    attaching: bool,
    attach_tried: Option<Instant>,
    attach_failed: Option<String>,
    /// The game the launcher started for the room runs, with the module's session around it.
    pub(super) playing: bool,
    /// The room's game on its way from Play into the room.
    pub(super) start: super::manager_start::Start,
    pub(crate) view: View,
    pub(crate) rooms: Vec<Listed>,
    pub(crate) rooms_loaded: bool,
    pub(crate) rooms_failed: bool,
    /// Why the last read of the rooms had no module to ask with.
    pub(super) no_module: Option<String>,
    pub(super) rooms_loading: bool,
    rooms_read: Option<Instant>,
    pub(super) kept: super::manager_careers::Kept,
    /// The room the player left or that closed, until one is open again.
    pub(super) left: Option<super::manager_left::Left>,
    /// Why the server refuses F1 Manager 2024 rooms: an older server, or no access.
    pub(crate) refused: Option<String>,
    /// The refusal is for the account's role, which the player can get.
    pub(super) needs_role: bool,
    pub(crate) working: Option<Work>,
    pub(crate) error: Option<String>,
    pub(crate) dialog: Option<Dialog>,
    /// Whether the section was on the screen a second ago.
    shown_before: bool,
    /// Whether the game that makes a room's career goes on in the room, as the module said when the page was opened.
    pub(super) one_start: Option<bool>,
    pub(crate) pending: Option<Pending>,
    /// The window that starts the game again for the room once the game that made its career has closed.
    pub(crate) relaunch: Option<AnyWindowHandle>,
    pub(crate) first: Entity<InputState>,
    pub(crate) last: Entity<InputState>,
    pub(crate) room_name: Entity<InputState>,
    /// The room's addons this computer hasn't installed at the room's versions, read when the room changes.
    pub(crate) missing: Vec<MissingAddon>,
    /// The addons installed here when [`Self::missing`] was last read.
    pub(super) installed: super::manager_addons::Installed,
    /// The player's addons that are off while they play in this room.
    pub(super) off: super::manager_addons::Off,
    /// The room addons on their way here.
    pub(crate) getting: super::manager_addons::Getting,
    pub(crate) code: Entity<InputState>,
    pub(crate) scroll: ScrollHandle,
    /// Where the Create dialog's row of career types is scrolled to.
    pub(crate) kinds_scroll: ScrollHandle,
    pub(crate) smooth: crate::ui::scroll::SmoothScroll,
    pub(crate) shown: super::manager_shown::Shown,
    pub(crate) trading: super::manager_trade::Trading,
    /// The MANAGER TOOLS expanders that are open, by tool key.
    pub(crate) tools_open: Vec<&'static str>,
    /// The live-ready check this launcher last reported to the room.
    pub(crate) reported: Option<mp::report::Report>,
    asking: Asking<RoomSays>,
    /// Whether this computer's copy can go into a room.
    pub(crate) copy_check: super::copy_check::CopyCheck,
    /// When the launcher's CPU time was last read in this room, and what it was.
    load: Option<(Instant, Duration)>,
}

impl ManagerRooms {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            watching: None,
            arming: false,
            arm_failed: None,
            held: None,
            other_launcher: None,
            not_back: None,
            attach_due: false,
            attaching: false,
            attach_tried: None,
            attach_failed: None,
            playing: false,
            start: Default::default(),
            view: View::default(),
            rooms: Vec::new(),
            rooms_loaded: false,
            rooms_failed: false,
            no_module: None,
            rooms_loading: false,
            rooms_read: None,
            kept: Default::default(),
            left: None,
            refused: None,
            needs_role: false,
            freeing: None,
            working: None,
            error: None,
            dialog: None,
            shown_before: false,
            one_start: None,
            pending: None,
            relaunch: None,
            first: cx.new(|cx| InputState::new(window, cx).placeholder(tr("First name"))),
            last: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Last name"))),
            room_name: cx.new(|cx| InputState::new(window, cx).placeholder(tr("Room name (optional)"))),
            missing: Vec::new(),
            installed: Default::default(),
            off: Default::default(),
            getting: Default::default(),
            code: cx.new(|cx| InputState::new(window, cx).placeholder("F1-ABC123")),
            scroll: ScrollHandle::new(),
            kinds_scroll: ScrollHandle::new(),
            smooth: Default::default(),
            shown: Default::default(),
            trading: Default::default(),
            tools_open: Vec::new(),
            reported: None,
            asking: Asking::default(),
            copy_check: Default::default(),
            load: None,
        }
    }

    /// Writes the launcher's own CPU time to the log once a minute in a room, the room's module with it: that
    /// runs in this process.
    fn log_load(&mut self, in_room: bool) {
        if !in_room {
            self.load = None;
            return;
        }
        if self.load.is_some_and(|(at, _)| at.elapsed() < LOAD_EVERY) {
            return;
        }
        let Some(now) = own_cpu() else { return };
        if let Some((at, was)) = self.load.replace((Instant::now(), now)) {
            note(&format!(
                "multiplayer: F1 Manager 2024: load: {:.0} s; CPU: the launcher {:.2} s",
                at.elapsed().as_secs_f64(),
                now.saturating_sub(was).as_secs_f64()
            ));
        }
    }
}

/// How long the window waits for the module each second.
const ROOM_SAYS_WITHIN: Duration = Duration::from_millis(250);

/// How old an answer the module gave too late may be to still go on the page: without it, a module that always takes a
/// little longer would never be heard.
const ROOM_SAID_GOOD_FOR: Duration = Duration::from_secs(3);

/// What the module says about the room this launcher is in, all empty without the module.
#[derive(Default)]
struct RoomSays {
    client: Option<Arc<Client>>,
    room: Option<Room>,
    live: mp::Live,
    /// The room's career replaced a save of the player's own.
    replaced: bool,
    /// This computer's live-ready check, while the room is watched.
    report: Option<mp::report::Report>,
}

/// What an action needs off the UI thread.
#[derive(Debug, Clone)]
pub(super) struct Ask {
    pub(super) root: PathBuf,
    pub(super) token: String,
    pub(super) user: String,
    /// The account's display name, which a player new to a career starts it with.
    display: String,
    pub(super) copy: Option<PathBuf>,
}

impl Ask {
    /// The module, loaded for this sign-in.
    pub(super) fn ready(&self) -> Result<Arc<Client>, String> {
        mp::load(&self.root, &self.token).map_err(|e| sentence(&module_why(&e)))
    }

    /// Runs `f` with where the launcher works now: the saves folder, what this computer brings to a room, and
    /// whether the game runs.
    pub(super) fn with<T>(&self, f: impl FnOnce(&Here) -> Result<T, String>) -> Result<T, String> {
        let saves = saves_folder()?;
        let here = Here::read(&self.root, &saves, self.copy.as_deref());
        f(&here).map_err(|e| sentence(&e))
    }

    /// Refuses a copy of the game that can't go into a room.
    pub(super) fn copy_fits(&self) -> Result<(), String> {
        self.copy
            .as_deref()
            .map_or(Ok(()), |copy| super::copy_check::check(&self.root, copy))
    }
}

pub(super) fn saves_folder() -> Result<PathBuf, String> {
    saves::folder().ok_or_else(|| {
        tr("F1 Manager 2024's saves folder wasn't found. Play the game once and save a career.").to_owned()
    })
}

/// What a player is told when the room they are in brings a host's edit they hadn't seen: the newest one's summary.
pub(crate) fn host_edit_news(was: Option<&Room>, now: Option<&Room>) -> Option<String> {
    let (was, now) = (was?, now?);
    let newest = now.edits.last().filter(|_| !now.host && was.code == now.code)?;
    if was.edits.last().is_some_and(|e| e.version >= newest.version) {
        return None;
    }
    Some(match newest.summary.trim() {
        "" => tr("The host edited the career.").to_owned(),
        summary => trf!(
            "The host edited the career: {summary}",
            summary = sentence(summary)
        ),
    })
}

/// What a player is told when the room they are in plays with other addons than it did: the host updated them. `lacks`:
/// some of them aren't here yet, and the launcher gets them by itself (`auto`) or the player does. There is nothing to get
/// after the host only took one out.
pub(crate) fn room_addons_news(
    was: Option<&Room>,
    now: Option<&Room>,
    lacks: bool,
    auto: bool,
) -> Option<String> {
    let (was, now) = (was?, now?);
    let (had, has) = (was.played_set(), now.played_set());
    (!now.host && was.code == now.code && !had.is_empty() && had != has).then(|| match (lacks, auto) {
        (true, true) => {
            tr("The host updated the room's addons. The launcher installs them for you.").to_owned()
        }
        (true, false) => {
            tr("The host updated the room's addons. Get them before the next session.").to_owned()
        }
        (false, _) => tr("The host updated the room's addons. You have every addon you need.").to_owned(),
    })
}

/// Whether the host can update the room's addons: the module keeps them ([`Room::room_addons`]).
pub(crate) fn can_update_addons(room: &Room) -> bool {
    room.host && room.room_addons
}

/// Whether the join dialog offers "Get room addons" for the room looked at: the module can tell its addons before
/// joining, and the player's game can't play the career yet.
pub(crate) fn can_get_addons(look: &Look) -> bool {
    look.room_addons && !look.problems.is_empty()
}

/// The addons the room looked at needs from this computer, read with the look. None when the module can't say them.
fn addons_for(client: &Client, token: &str, here: &Here, look: &Look) -> Vec<MissingAddon> {
    if !can_get_addons(look) {
        return Vec::new();
    }
    match client.room_addons(token, here, Some(&look.code)) {
        Ok(read) => read.missing,
        Err(e) => {
            note(&format!(
                "multiplayer: F1 Manager 2024: the room's addons couldn't be read: {e}"
            ));
            Vec::new()
        }
    }
}

/// `text` as a sentence: a capital first letter and a full stop.
pub(crate) fn sentence(text: &str) -> String {
    let text = text.trim();
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().chain(chars).collect();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// A room's code as the room server keeps it, from a link or what a player typed: `abc123` is `F1-ABC123`.
pub(crate) fn room_code(text: &str) -> String {
    let code = text.trim().to_uppercase();
    match code.starts_with("F1-") {
        true => code,
        false => format!("F1-{code}"),
    }
}

/// Why the server refuses the section as a whole, from a refused call: a server from before F1 Manager 2024
/// rooms, or an account without access. Anything else is a passing failure.
pub(crate) fn refused(e: &Refusal) -> Option<String> {
    match e.reason.as_str() {
        "unsupported" | "not_allowed" => Some(sentence(&e.message)),
        _ => None,
    }
}

/// What the room's live connection says, when there is something to say.
pub(crate) fn link_line(link: &Link) -> Option<(String, Mood)> {
    match link {
        Link::Off => None,
        Link::Connecting => Some((tr("Connecting to the room…").to_owned(), Mood::Muted)),
        Link::Live => Some((tr("Connected").to_owned(), Mood::Good)),
        Link::Down(_) => Some((tr("Reconnecting to the room…").to_owned(), Mood::Waiting)),
        Link::Closed(why) => Some((sentence(why), Mood::Waiting)),
    }
}

/// How long ago `at` was at `now`, both in Unix seconds: "just now", "4 min ago", "2 h ago".
pub(crate) fn ago(at: i64, now: i64) -> String {
    let mins = (now - at).max(0) / 60;
    match mins {
        0 => tr("just now").to_owned(),
        1..60 => trf!("{count} min ago", count = mins),
        _ => trf!("{count} h ago", count = mins / 60),
    }
}

/// What became of the room's game an earlier launcher may have left open.
enum Attached {
    /// There is none.
    Not,
    /// Not yet, with why when it failed.
    Later(Option<String>),
    OtherCore,
    Game(Box<swofty_core::games::Started>, Option<usage::Session>),
}

/// Finds the game of `room` an earlier launcher left open in `copy` and has the module go on with it, off the UI thread.
fn attach(root: &Path, copy: &Path, room: &Room, client: &Client) -> Attached {
    let open = match mp::attach::find(root, copy, room, swofty_core::catalog::now_secs()) {
        mp::attach::Left::Nothing => return Attached::Not,
        mp::attach::Left::Held => return Attached::Later(None),
        mp::attach::Left::OtherCore => return Attached::OtherCore,
        mp::attach::Left::Game(open) => open,
    };
    match client.session_attach(copy, &open.grant) {
        Ok(lines) => {
            for line in lines {
                note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
            }
            let usage = usage::Session::start(root, GameId::F1Manager24, copy, None);
            Attached::Game(Box::new(open.started), usage)
        }
        Err(e) => Attached::Later(Some(e)),
    }
}

/// The sign-in the module's room connection runs on. While the room's game is `playing`, an answer that this account
/// isn't cleared doesn't end it: the server can say so for a while after a restart, before it knows its players again,
/// and it closes the room itself for a player it doesn't let in. A sign-in that ended or was banned is gone, so it ends.
pub(crate) fn watch_token(session: Option<&Session>, playing: bool) -> Option<String> {
    let s = session?;
    (playing || s.allowed_in(GAME) != Some(false)).then(|| s.token.clone())
}

impl Shell {
    pub(crate) fn manager_token(&self) -> Option<String> {
        watch_token(self.account.session.as_ref(), false)
    }

    pub(super) fn manager_copy(&self) -> Option<PathBuf> {
        self.games
            .side_of(GameId::F1Manager24)
            .and_then(|s| s.copy())
            .map(|c| c.dir.clone())
    }

    /// Why this computer's game can't manage a team in a live room, from the look at its copy and its live-ready check.
    pub(crate) fn manager_live_refusal(&self) -> Option<String> {
        if let Some(block) = self.manager.copy_check.block() {
            return Some(super::copy_check::block_text(block).to_owned());
        }
        mp::report::of(&self.store.root, self.manager_copy().as_deref())
            .and_then(|r| r.unfit())
            .map(|u| {
                note(&format!(
                    "multiplayer: F1 Manager 2024: this copy can't manage a team: {u:?}"
                ));
                super::copy_check::unfit_text(&u)
            })
    }

    pub(crate) fn manager_access(&self) -> Access {
        let allowed = self.account.session.as_ref().and_then(|s| s.allowed_in(GAME));
        access(self.signed_in(), allowed)
    }

    /// Whether F1 Manager 2024 runs or is starting from the launcher.
    pub(crate) fn manager_running(&self) -> bool {
        self.games
            .side_of(GameId::F1Manager24)
            .is_some_and(|s| s.run.is_some() || s.starting)
            || (cfg!(debug_assertions) && std::env::var_os("SWOFTY_FAKE_F1M_RUNNING").is_some())
    }

    pub(crate) fn manager_in_room(&self) -> bool {
        self.manager.view.room.is_some()
    }

    /// The F1 Manager 2024 room this launcher is in, as presence names it.
    pub(crate) fn manager_room_now(&self) -> Option<RoomNow> {
        let room = self.manager.view.open_room()?;
        Some(RoomNow {
            code: room.code.clone(),
            coop: false,
            shared_career: true,
            members: room.members.len().max(1),
            seats: SEATS,
        })
    }

    pub(super) fn manager_ask(&self) -> Result<Ask, String> {
        let s = self
            .account
            .session
            .as_ref()
            .ok_or_else(|| tr("Sign in to play multiplayer.").to_owned())?;
        if s.allowed_in(GAME) == Some(false) {
            return Err(self.manager_denied());
        }
        let user = s.id.clone().filter(|i| !i.is_empty()).ok_or_else(|| {
            tr("Sign out and in again: the launcher doesn't know your account's id yet.").to_owned()
        })?;
        Ok(Ask {
            root: self.store.root.clone(),
            token: s.token.clone(),
            user,
            display: s.name.clone(),
            copy: self.manager_copy(),
        })
    }

    /// Why this account can't play: the server's own words when a call was refused for it.
    pub(crate) fn manager_denied(&self) -> String {
        self.manager.refused.clone().unwrap_or_else(|| {
            tr("F1 Manager 2024 multiplayer needs the Multiplayer Access role.").to_owned()
        })
    }

    /// What the module says about the room now, or said within [`ROOM_SAID_GOOD_FOR`] when it took longer than
    /// [`ROOM_SAYS_WITHIN`]; none until then.
    fn manager_ask_room(&mut self) -> Option<RoomSays> {
        let _step = ui_step("asking the room software about the room");
        let Some(client) = mp::loaded() else {
            return Some(RoomSays::default());
        };
        let watching = self.manager.watching.is_some();
        let (root, copy) = (self.store.root.clone(), self.manager_copy());
        let after = |took: Duration| {
            note(&format!(
                "multiplayer: F1 Manager 2024: the room software answered after {:.1} s",
                took.as_secs_f64()
            ));
        };
        let heard = self
            .manager
            .asking
            .ask(ROOM_SAYS_WITHIN, ROOM_SAID_GOOD_FOR, after, move || {
                let room = client.room();
                RoomSays {
                    live: client.live(),
                    replaced: room.as_ref().is_some_and(|r| client.replaced_own_save(r)),
                    report: room
                        .as_ref()
                        .filter(|_| watching)
                        .and_then(|_| mp::report::of(&root, copy.as_deref())),
                    room,
                    client: Some(client),
                }
            });
        match heard {
            Heard::Said(says) => Some(says),
            Heard::Late => {
                note(
                    "multiplayer: F1 Manager 2024: the room software takes long to answer; going on without it",
                );
                None
            }
            Heard::Waiting => None,
        }
    }

    /// Keeps the module's room watcher running while this launcher is in a room and signed in, and the page's view
    /// of the room current. Runs right after the launcher did something with the room.
    pub(crate) fn manager_tick(&mut self, cx: &mut Context<Self>) {
        self.manager.asking.outdate();
        self.manager_each_second(cx);
    }

    /// [`Shell::manager_tick`] for each second in between, which may go by an answer that came late.
    pub(crate) fn manager_each_second(&mut self, cx: &mut Context<Self>) {
        if super::manager_preview::hold(self, cx) {
            return;
        }
        let token = self.manager_token();
        if let Some(t) = &token
            && mp::loaded().is_none()
        {
            mp::load_in_background(&self.store.root, t);
        }
        for line in mp::take_lines() {
            note(&format!("multiplayer: F1 Manager 2024: {line}"));
        }
        let Some(RoomSays {
            client,
            room,
            live,
            replaced,
            report,
        }) = self.manager_ask_room()
        else {
            return;
        };
        let running = self.manager_running();
        let playing = self.manager.watching.is_some() && running;
        let want = room
            .as_ref()
            .and_then(|_| watch_token(self.account.session.as_ref(), playing));
        let shown = self.games.active == GameId::F1Manager24 && self.navigation.page == Page::Multiplayer;
        let opened = !std::mem::replace(&mut self.manager.shown_before, shown) && shown;
        if opened {
            self.ask_room_software();
        }
        if let Some(c) = client
            .as_ref()
            .filter(|_| opened || (shown && self.manager.one_start.is_none()))
        {
            self.manager.one_start = Some(c.one_start());
        }
        if let Some(t) = token.as_ref().filter(|_| shown || room.is_some()) {
            mp::NEWER.ask(t);
        }
        let own_fix = OwnFix::of(self.updates.knows_newer_launcher(), mp::NEWER.newer());
        let m = &mut self.manager;
        if want.is_none()
            && m.watching.take().is_some()
            && let Some(c) = client
        {
            cx.background_executor()
                .spawn(async move { c.live_stop() })
                .detach();
        }
        if m.watching.is_some() && live.link.is_none() && !m.arming {
            m.watching = None;
        }
        if room.is_none() {
            m.held = None;
        }
        if room.is_none() || live.link == Some(Link::Live) {
            m.not_back = None;
        }
        let bringing = m.working == Some(Work::BringHere);
        let again = if m.held.is_some() { ATTACH_RETRY } else { ARM_RETRY };
        let retry = m.arm_failed.is_none_or(|t| t.elapsed() >= again);
        if let Some(token) =
            want.filter(|t| m.watching.as_ref() != Some(t) && !m.arming && !bringing && retry)
        {
            self.manager_arm(token, cx);
        }
        if let Some(room) = &room {
            self.manager_attach(room, cx);
        }
        let other = self.manager_other(live.link.as_ref(), live.link_code.as_deref(), cx);
        let view = View {
            room,
            link: live.link,
            link_code: live.link_code,
            other,
            online: live.online,
            outdated: live.outdated,
            own_fix,
            running,
            live: live.live,
            replaced,
        };
        // The module takes the check once it has the room's connection, so it goes out right after that and again with
        // each new one.
        match (view.room.is_some(), report) {
            (true, Some(report))
                if self.manager.watching.is_some() && self.manager.reported.as_ref() != Some(&report) =>
            {
                self.manager_report_live(report, cx);
            }
            (false, _) => self.manager.reported = None,
            _ => {}
        }
        self.manager.log_load(view.room.is_some());
        if view != self.manager.view {
            let was = self.manager.view.room.as_ref();
            let missing =
                (was.map(Room::played_set) != view.room.as_ref().map(Room::played_set)).then(|| {
                    view.room
                        .as_ref()
                        .map(|r| mp::missing_room_addons(&self.store.root, r.played_set()))
                        .unwrap_or_default()
                });
            let lacks = missing.as_ref().is_some_and(|m| !m.is_empty());
            for text in [
                host_edit_news(was, view.room.as_ref()),
                room_addons_news(was, view.room.as_ref(), lacks, self.prefs.room_addons_auto),
            ]
            .into_iter()
            .flatten()
            {
                post(Notification::info(text), cx);
            }
            if let Some(missing) = missing {
                self.manager.getting.settle();
                self.manager.missing = missing;
            }
            if let Some(Link::Down(why)) = &view.link
                && self.manager.view.link != view.link
            {
                note(&format!(
                    "multiplayer: F1 Manager 2024: the room's connection dropped: {why}"
                ));
            }
            let was_open = self.manager.view.open_room().is_some();
            self.manager.view = view;
            if was_open {
                self.manager_closed_check();
            }
            self.manager_choice_check();
            self.career_room_check(cx);
            cx.notify();
        }
        let _step = ui_step("following the F1 Manager 2024 room");
        self.manager_missing_check(cx);
        self.manager_addons_auto(cx);
        self.manager_addons_check(cx);
        self.manager_off_check(cx);
        self.manager_start_tick(cx);
        self.manager_left_tick(cx);
        self.career_lease(cx);
        self.manager_trades_poll(cx);
        self.manager_born_tick(cx);
        self.manager_look_at_copy(cx);
        self.manager.freeing = still_asked(self.manager.freeing.take(), self.manager.view.room.as_ref());
        // The countdown for a player whose launcher was lost moves each second, and goes once it has passed.
        let now = crate::services::game::now_secs();
        let lost = |m: &mp::Member| m.lost_until.is_some_and(|until| until + 2 > now as u64);
        if self
            .manager
            .view
            .room
            .as_ref()
            .is_some_and(|r| r.members.iter().any(lost))
        {
            cx.notify();
        }
        if shown && swofty_core::online::modules::progress(mp::MODULE).is_some() {
            cx.notify();
        }
        if shown {
            self.manager_read_logos(cx);
        }
        let due = self.manager.rooms_read.is_none_or(|t| t.elapsed() >= ROOMS_EVERY);
        if shown && due && self.manager.view.room.is_none() {
            self.manager_list(cx);
        }
        let roomless = self.manager.view.room.is_none() || self.manager_room_closed();
        if shown && roomless && self.manager.kept.due() {
            self.manager_read_careers(cx);
        }
    }

    /// Leaves the room to the launcher on this PC that runs its game, and connects again once that one is gone.
    pub(super) fn manager_stay_out(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.manager;
        m.held = Some(Other::Playing);
        m.arm_failed = Some(Instant::now());
        note(STAYS_OUT);
        if m.watching.take().is_some()
            && let Some(client) = mp::loaded()
        {
            cx.background_executor()
                .spawn(async move { client.live_stop() })
                .detach();
        }
        cx.notify();
    }

    /// Where the room is open when this launcher doesn't have it.
    fn manager_other(
        &mut self,
        link: Option<&Link>,
        code: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<Other> {
        let copy = self.manager_copy();
        let root = self.store.root.clone();
        let looked = &mut self.manager.other_launcher;
        let other = manager_other::other(self.manager.held, link, code, || match *looked {
            Some((at, seen)) if at.elapsed() < OTHER_EVERY => seen,
            before => {
                let seen = manager_other::look(&root, copy.as_deref(), before.map(|(_, seen)| seen));
                *looked = Some((Instant::now(), seen));
                seen
            }
        });
        if other == Some(Other::Playing) && self.manager.held.is_none() {
            self.manager_stay_out(cx);
            return other;
        }
        if other.is_none() {
            *looked = None;
        }
        other
    }

    fn manager_arm(&mut self, token: String, cx: &mut Context<Self>) {
        self.manager.arming = true;
        let stayed_out = self.manager.held.is_some();
        let root = self.store.root.clone();
        let copy = self.manager_copy();
        let signed = token.clone();
        cx.spawn(async move |this, cx| {
            let armed = cx
                .background_executor()
                .spawn(async move {
                    // Each failure as the page says it and as the log keeps it.
                    let both = |said: String| (said.clone(), said);
                    let saves = saves_folder().map_err(both)?;
                    let client =
                        mp::load(&root, &signed).map_err(|e| (sentence(&module_why(&e)), module_log(&e)))?;
                    // The server keeps one connection per account: this one would put the other launcher out.
                    let plays = manager_other::plays(&root, copy.as_deref(), client.room().as_ref());
                    let held = manager_other::keeps_out(plays, stayed_out, manager_other::another_launcher);
                    if held.is_some() {
                        return Ok(held);
                    }
                    client
                        .live_start(&signed, &Here::read(&root, &saves, copy.as_deref()))
                        .map(|()| None)
                        .map_err(|e| both(sentence(&e)))
                })
                .await;
            this.update(cx, |this, cx| {
                let m = &mut this.manager;
                m.arming = false;
                // An answer from before would say there is no connection.
                m.asking.outdate();
                let held = armed.as_ref().ok().copied().flatten();
                if held.is_some() && m.held.is_none() {
                    note(STAYS_OUT);
                }
                if armed.is_ok() {
                    m.held = held;
                }
                match armed {
                    Ok(Some(_)) => m.arm_failed = Some(Instant::now()),
                    Ok(None) => {
                        m.watching = Some(token);
                        m.reported = None;
                        m.arm_failed = None;
                        m.attach_due = true;
                        m.attach_tried = None;
                        m.attach_failed = None;
                    }
                    Err((said, logged)) => {
                        note(&format!("multiplayer: F1 Manager 2024: {logged}"));
                        m.arm_failed = Some(Instant::now());
                        m.error = Some(said);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether Play waits for now, and says why: the launcher is taking up a game an earlier one left open, which a Play
    /// would end, or it gets the room's addons first.
    pub(crate) fn manager_taking_up(&mut self, cx: &mut Context<Self>) -> bool {
        if self.manager.attaching {
            post(
                Notification::info(tr(
                    "F1 Manager 2024 is being checked. Press Play again in a moment.",
                )),
                cx,
            );
        }
        let bringing = self.manager.working == Some(Work::BringHere);
        if bringing {
            post(
                Notification::info(tr(
                    "Your room is being brought here. Press Play again in a moment.",
                )),
                cx,
            );
        }
        let held = self.manager.held;
        if let Some(other) = held {
            post(Notification::warning(other.no_play(self.manager_running())), cx);
        }
        let live = mp::loaded().map(|c| c.live()).unwrap_or_default();
        let there = manager_other::refuses_play(self.manager.view.other, live.link.as_ref(), live.link_age)
            .filter(|_| held.is_none());
        if let Some(why) = there {
            post(Notification::warning(why), cx);
        }
        self.manager.attaching
            || bringing
            || held.is_some()
            || there.is_some()
            || self.manager_addons_first(cx)
    }

    /// Goes on with the room's game when an earlier launcher left it open: the module's session starts around it and the
    /// launcher follows it as if it had started it.
    fn manager_attach(&mut self, room: &Room, cx: &mut Context<Self>) {
        let starting = self.games.side_of(GameId::F1Manager24).is_none_or(|s| s.starting);
        let m = &mut self.manager;
        let wait = m.attach_tried.is_some_and(|t| t.elapsed() < ATTACH_RETRY);
        if !m.attach_due || m.watching.is_none() || m.arming || m.attaching || starting || wait {
            return;
        }
        let (Some(copy), Some(client)) = (self.manager_copy(), mp::loaded()) else {
            return;
        };
        self.manager.attaching = true;
        self.manager.attach_tried = Some(Instant::now());
        let (root, room) = (self.store.root.clone(), room.clone());
        cx.spawn(async move |this, cx| {
            let attached = cx
                .background_executor()
                .spawn(async move { attach(&root, &copy, &room, &client) })
                .await;
            this.update(cx, |this, cx| {
                let m = &mut this.manager;
                m.attaching = false;
                match attached {
                    Attached::Not => m.attach_due = false,
                    Attached::Later(why) => {
                        if why.is_some() && why != m.attach_failed {
                            note(&format!(
                                "multiplayer: F1 Manager 2024: the room's open game: {}",
                                why.as_deref().unwrap_or_default()
                            ));
                        }
                        m.attach_failed = why;
                    }
                    Attached::OtherCore => {
                        m.attach_due = false;
                        note("multiplayer: F1 Manager 2024: the room's open game has another version of the core");
                        post(
                            Notification::warning(tr(
                                "F1 Manager 2024 is still open with another version of the launcher's files, so it can't go on in your room. Close the game, then press Play.",
                            )),
                            cx,
                        );
                    }
                    Attached::Game(started, usage) => {
                        m.attach_due = false;
                        m.playing = true;
                        if this.take_up_game(GameId::F1Manager24, *started, usage) {
                            post(
                                Notification::info(tr("Your game was still open, so the room goes on with it.")),
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the section: the open rooms read again.
    pub(crate) fn enter_manager_rooms(&mut self, cx: &mut Context<Self>) {
        self.ask_room_software();
        self.manager.rooms_read = None;
        self.manager.kept.look_again();
        self.manager.copy_check.look_again();
        self.manager_read_shown(cx);
        self.manager_tick(cx);
    }

    pub(crate) fn manager_list(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.manager_token() else {
            return;
        };
        if self.manager.rooms_loading {
            return;
        }
        self.manager.rooms_loading = true;
        self.manager.rooms_read = Some(Instant::now());
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let (got, no_module) = cx
                .background_executor()
                .spawn(async move {
                    match mp::load_unasked(&root, &token) {
                        Ok(client) => (client.rooms(&token), None),
                        Err(e) => (Err(Refusal::of(&e)), Some(sentence(&module_why(&e)))),
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                let m = &mut this.manager;
                m.rooms_loading = false;
                m.rooms_loaded = true;
                m.no_module = no_module;
                match got {
                    Ok(rooms) => {
                        m.rooms = rooms;
                        m.rooms_failed = false;
                        m.refused = None;
                        m.needs_role = false;
                    }
                    Err(e) => {
                        m.refused = refused(&e);
                        m.needs_role = e.reason == "not_allowed";
                        m.rooms_failed = true;
                        if m.refused.is_some() {
                            m.rooms.clear();
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Sends the host's DB Editor save of the room's save `path` to the room as the host's edit, changing what
    /// `summary` says, off the UI thread.
    pub(crate) fn manager_career_edited(&mut self, path: PathBuf, summary: String, cx: &mut Context<Self>) {
        let ask = match self.manager_ask() {
            Ok(a) => a,
            Err(e) => {
                post(Notification::error(e), cx);
                return;
            }
        };
        cx.spawn(async move |this, cx| {
            let sent = cx
                .background_executor()
                .spawn(async move {
                    let client = ask.ready()?;
                    ask.with(|here| client.career_edited(&ask.token, here, &path, &summary))
                })
                .await;
            this.update(cx, |this, cx| {
                match sent {
                    Ok(room) => post(Notification::success(sentence(&room.status)), cx),
                    Err(e) => post(
                        Notification::error(trf!("Your edit didn't reach the room: {e}", e = e)),
                        cx,
                    ),
                }
                this.manager_tick(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Runs `job` off the UI thread for `work` with what an action needs, then `done` with its result.
    pub(super) fn manager_run<T: Send + 'static>(
        &mut self,
        work: Work,
        job: impl FnOnce(&Ask, &Client) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Shell, Result<T, String>, &mut Context<Shell>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.manager.working.is_some() {
            return;
        }
        let ask = match self.manager_ask() {
            Ok(a) => a,
            Err(e) => {
                self.manager.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.manager.working = Some(work);
        self.manager.error = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { ask.ready().and_then(|client| job(&ask, &client)) })
                .await;
            this.update(cx, |this, cx| {
                this.manager.working = None;
                done(this, result, cx);
                this.manager_tick(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn manager_open_join(&mut self, cx: &mut Context<Self>) {
        self.manager.error = None;
        self.manager.dialog = Some(Dialog::Join(Join::default()));
        self.ask_room_software();
        cx.notify();
    }

    /// Looks at the room `code` for the team pick, which joins it on the server until the player goes on or not.
    pub(crate) fn manager_look(&mut self, code: String, cx: &mut Context<Self>) {
        let code = code.trim().to_uppercase();
        if code.is_empty() {
            return;
        }
        self.manager.dialog = Some(Dialog::Join(Join::default()));
        self.manager_run(
            Work::Look,
            move |ask, client| {
                ask.copy_fits()?;
                ask.with(|here| {
                    let look = client.look(&ask.token, &ask.user, here, &code)?;
                    let addons = addons_for(client, &ask.token, here, &look);
                    Ok((look, addons))
                })
            },
            |this, got: Result<(Look, Vec<MissingAddon>), String>, _| {
                let Some(Dialog::Join(j)) = this.manager.dialog.as_mut() else {
                    if let Ok((look, _)) = got {
                        this.manager_forget(look.code);
                    }
                    return;
                };
                match got {
                    Ok((look, addons)) => {
                        this.manager.getting.settle();
                        j.took(look, addons);
                    }
                    Err(e) => this.manager.error = Some(e),
                }
            },
            cx,
        );
    }

    /// Looks at the room in the join dialog again after its addons came, with the dialog as it is meanwhile.
    pub(super) fn manager_look_again(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Join(Join { look: Some(look), .. })) = &self.manager.dialog else {
            return;
        };
        let code = look.code.clone();
        let asked = code.clone();
        self.manager_run(
            Work::Look,
            move |ask, client| {
                ask.with(|here| {
                    let look = client.look(&ask.token, &ask.user, here, &code)?;
                    let addons = addons_for(client, &ask.token, here, &look);
                    Ok((look, addons))
                })
            },
            move |this, got: Result<(Look, Vec<MissingAddon>), String>, _| {
                let same = |j: &&mut Join| j.look.as_ref().is_some_and(|l| l.code == asked);
                let dialog = match this.manager.dialog.as_mut() {
                    Some(Dialog::Join(j)) => Some(j).filter(same),
                    _ => None,
                };
                let Some(j) = dialog else {
                    if let Ok((look, _)) = got {
                        this.manager_forget(look.code);
                    }
                    return;
                };
                match got {
                    Ok((look, addons)) => {
                        this.manager.getting.settle();
                        j.took_again(look, addons);
                    }
                    Err(e) => {
                        j.asked_again = true;
                        this.manager.error = Some(e);
                    }
                }
            },
            cx,
        );
    }

    /// Joins the room `code` from a friend's activity or an invite: F1 Manager 2024's Multiplayer page with the
    /// team pick of that room.
    pub(crate) fn manager_join_from(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_game_then(GameId::F1Manager24, window, cx, move |shell, _, cx| {
            shell.open_page(Page::Multiplayer, cx);
            let code = room_code(&code);
            if let Some(other) = shell.manager_unasked(&code) {
                shell.manager_forget(other);
            }
            let view = &shell.manager.view;
            match from_invite(
                view.room.as_ref(),
                view.link.as_ref(),
                shell.manager_running(),
                &code,
            ) {
                FromInvite::Look => shell.manager_look(code, cx),
                FromInvite::Here => cx.notify(),
                FromInvite::Switch => shell.manager_switch(code, cx),
                FromInvite::Ask => {
                    shell.manager.error = None;
                    shell.manager.dialog = Some(Dialog::Switch(code));
                    cx.notify();
                }
            }
        });
    }

    /// Closes the question about moving to a room other than `code`, and gives that room: a link's is joined already.
    fn manager_unasked(&mut self, code: &str) -> Option<String> {
        match &self.manager.dialog {
            Some(Dialog::Switch(other)) if other != code => {
                let other = other.clone();
                self.manager.dialog = None;
                Some(other)
            }
            _ => None,
        }
    }

    /// Moves from the room this launcher is in to the room `code`: back to the same career with its team, or to the
    /// other career's team pick.
    pub(crate) fn manager_switch(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(room) = self.manager.view.room.clone() else {
            self.manager_look(code, cx);
            return;
        };
        if let Some(work) = self.manager.working {
            // One of these may be on its way into that very room.
            if !matches!(work, Work::Look | Work::Join | Work::Rejoin) {
                self.manager_forget(code);
            }
            return;
        }
        let closed = matches!(self.manager.view.link, Some(Link::Closed(_)));
        let stays = super::manager_careers::stays_line(&room);
        let old = room.clone();
        self.manager.dialog = Some(Dialog::Join(Join::default()));
        self.manager_run(
            Work::Look,
            move |ask, client| {
                if let Err(e) = ask.copy_fits() {
                    client.forget(&ask.token, &code).ok();
                    return Err(e);
                }
                // Leaving takes the kept save away.
                let held = mp::kept_save(&ask.root);
                let (moved, addons) = ask.with(|here| {
                    let rooms = Signed {
                        client,
                        token: &ask.token,
                        user: &ask.user,
                        here,
                    };
                    let moved = switch::switch(&rooms, &ask.root, &room, &code, closed)?;
                    let addons = match &moved {
                        Moved::Left { look: Ok(look), .. } => addons_for(client, &ask.token, here, look),
                        _ => Vec::new(),
                    };
                    Ok((moved, addons))
                })?;
                Ok((moved, addons, held))
            },
            move |this, got: Result<Switched, String>, cx| match got {
                Ok((Moved::Back(room), _, _)) => {
                    this.manager.dialog = None;
                    post(Notification::success(sentence(&room.status)), cx);
                }
                Ok((Moved::Left { look, last }, addons, held)) => {
                    this.manager_left(Some(old), last, held, stays, cx);
                    match look {
                        Ok(look) => match this.manager.dialog.as_mut() {
                            Some(Dialog::Join(j)) => {
                                this.manager.getting.settle();
                                j.took(look, addons);
                            }
                            _ => this.manager_forget(look.code),
                        },
                        Err(e) => this.manager.error = Some(sentence(&e)),
                    }
                }
                Err(e) => {
                    this.manager.dialog = None;
                    this.manager.error = Some(e);
                }
            },
            cx,
        );
    }

    /// Opens the room `code` from a `join:` link, which doesn't say the room's game: the room server says it, and an
    /// F1 Manager 2024 room opens its team pick, any other room F1 25's join as before.
    pub(crate) fn join_link(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        let code = room_code(&code);
        if self.manager.view.room.as_ref().is_some_and(|r| r.code == code) {
            self.show_game_then(GameId::F1Manager24, window, cx, |shell, _, cx| {
                shell.open_page(Page::Multiplayer, cx);
            });
            return;
        }
        let Some(token) = self.manager_token() else {
            self.join_from_invite(code, false, window, cx);
            return;
        };
        let root = self.store.root.clone();
        let other = self.manager_unasked(&code);
        cx.spawn_in(window, async move |this, cx| {
            let asked = code.clone();
            let plays = cx
                .background_executor()
                .spawn(async move {
                    mp::load(&root, &token).map_or(Plays::Other, |client| {
                        if let Some(other) = other {
                            client.forget(&token, &other).ok();
                        }
                        client.plays(&token, &asked)
                    })
                })
                .await;
            this.update_in(cx, |this, window, cx| match plays {
                Plays::Manager => {
                    if this.manager_ask().is_err() {
                        this.manager_forget(code.clone());
                    }
                    this.manager_join_from(code, window, cx);
                }
                Plays::Other => this.join_from_invite(code, false, window, cx),
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn manager_pick_team(&mut self, team: i64, cx: &mut Context<Self>) {
        if let Some(Dialog::Join(j)) = self.manager.dialog.as_mut() {
            j.team = Some(team);
            cx.notify();
        }
    }

    /// Joins the room in the join dialog, on a team or, with `spectate`, to watch it without one.
    pub(crate) fn manager_join(&mut self, spectate: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Join(Join {
            look: Some(look),
            team,
            ..
        })) = self.manager.dialog.as_ref()
        else {
            return;
        };
        let team = match (spectate, team) {
            (true, _) => None,
            (false, Some(team)) => Some(*team),
            (false, None) => return,
        };
        if let Some(why) = team.and(self.manager_live_refusal()) {
            self.manager.error = Some(why);
            cx.notify();
            return;
        }
        let code = look.code.clone();
        let handle = window.window_handle();
        self.manager_run(
            Work::Join,
            move |ask, client| {
                ask.copy_fits()?;
                ask.with(|here| client.join(&ask.token, &ask.user, &ask.display, here, &code, team))
            },
            move |this, joined: Result<Room, String>, cx| match joined {
                Ok(_) => {
                    this.manager.dialog = None;
                    let shell = cx.entity();
                    cx.defer(move |cx| {
                        handle
                            .update(cx, |_, window, cx| {
                                shell.update(cx, |s, cx| s.manager_play_room(window, cx));
                            })
                            .ok();
                    });
                }
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Closes the popup; a room looked at and not joined is left on the server.
    pub(crate) fn manager_close_dialog(&mut self, cx: &mut Context<Self>) {
        if self.manager.trading.dialog.take().is_some() {
            self.manager.trading.recheck();
            cx.notify();
            return;
        }
        let looked = match self.manager.dialog.take() {
            Some(Dialog::Join(Join { look: Some(look), .. })) => Some(look.code),
            // A link's room was joined to learn its game.
            Some(Dialog::Switch(code)) => Some(code),
            _ => None,
        };
        if let Some(code) = looked.filter(|_| self.manager.working != Some(Work::Join)) {
            self.manager_forget(code);
        }
        self.manager.error = None;
        cx.notify();
    }

    /// Leaves the room `code` on the server after a look that didn't end in a join.
    fn manager_forget(&self, code: String) {
        let (Some(token), Some(client)) = (self.manager_token(), mp::loaded()) else {
            return;
        };
        std::thread::spawn(move || client.forget(&token, &code).ok());
    }

    pub(crate) fn manager_leave(&mut self, cx: &mut Context<Self>) {
        let room = self.manager.view.room.clone();
        let stays = room.as_ref().and_then(super::manager_careers::stays_line);
        self.manager_run(
            Work::Leave,
            |ask, client| {
                let held = mp::kept_save(&ask.root);
                let last = client.leave(&ask.token).map_err(|e| sentence(&e))?;
                Ok((last, held))
            },
            move |this, left: Result<(Option<mp::LastDays>, Option<mp::KeptSave>), String>, cx| match left {
                Ok((last, held)) => this.manager_left(room, last, held, stays, cx),
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Frees the team of the player `user`, who is away from the room. They stay in the career.
    pub(crate) fn manager_free_team(&mut self, user: String, cx: &mut Context<Self>) {
        self.manager_run(
            Work::FreeTeam,
            move |_, client| client.free_team(&user).map_err(|e| sentence(&e)),
            |this, freed: Result<Room, String>, _| match freed {
                Ok(room) => this.manager.view.room = Some(room),
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Says what became of the career of the room just left: `stays`, or that the host's last days aren't on the server.
    fn manager_left(
        &mut self,
        room: Option<Room>,
        last: Option<mp::LastDays>,
        held: Option<mp::KeptSave>,
        stays: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        self.manager.kept.look_again();
        self.manager.left = room
            .and_then(|r| super::manager_left::Left::of(&r, Instant::now()))
            .map(|l| l.after(last.as_ref(), held));
        if let Some(last) = last.filter(|l| !l.saved) {
            note(&format!(
                "F1 Manager 2024: multiplayer: left without the last days: {}",
                last.why.as_deref().unwrap_or("no reason given")
            ));
            post(
                Notification::warning(super::manager_careers::behind_line(&last)),
                cx,
            );
        } else if let Some(line) = stays {
            post(Notification::info(line), cx);
        }
    }

    /// Opens the room again for its career after it closed, as its host.
    pub(crate) fn manager_reopen(&mut self, cx: &mut Context<Self>) {
        self.manager_reopen_over(None, cx);
    }

    /// Opens the room again instead of moving to the room `other`, which a link has joined already: the server opens
    /// no room for a player in another one.
    pub(crate) fn manager_reopen_over(&mut self, other: Option<String>, cx: &mut Context<Self>) {
        if self.manager.working.is_some() {
            return;
        }
        self.manager.dialog = None;
        self.manager_run(
            Work::Reopen,
            move |ask, client| {
                if let Some(other) = other {
                    client.forget(&ask.token, &other).ok();
                }
                ask.copy_fits()?;
                ask.with(|here| client.reopen(&ask.token, here))
            },
            |this, got: Result<Room, String>, _| {
                if let Err(e) = got {
                    this.manager.error = Some(e);
                }
            },
            cx,
        );
    }

    /// The host's "Update room addons" between sessions: the addons on now become the room's set.
    pub(crate) fn manager_update_room_addons(&mut self, cx: &mut Context<Self>) {
        let Some(room) = self.manager.view.room.as_ref().filter(|r| can_update_addons(r)) else {
            return;
        };
        let set = room.played_set().to_vec();
        self.manager_run(
            Work::UpdateAddons,
            move |ask, client| {
                swofty_core::games::f1_manager_24::tracks::ids::settle(&ask.root);
                ask.with(|here| {
                    let on = |id: &str| here.addons.iter().any(|(on, _)| on == id);
                    if let Some(id) = super::manager_addons::season_dropped(&set, on) {
                        let name = listed_name(&ask.root, id).unwrap_or_else(|| id.to_owned());
                        return Err(super::manager_addons::update_refused(&name));
                    }
                    client.room_addons_update(&ask.token, here)
                })
            },
            |this, got: Result<Room, String>, cx| match got {
                Ok(room) => post(Notification::success(sentence(&room.status)), cx),
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    pub(crate) fn manager_open_rejoin(&mut self, cx: &mut Context<Self>) {
        self.manager.error = None;
        self.manager.dialog = Some(Dialog::Rejoin);
        self.ask_room_software();
        cx.notify();
    }

    /// Joins the host's new room `code` for the same career after the old room closed.
    pub(crate) fn manager_rejoin(&mut self, code: String, cx: &mut Context<Self>) {
        let code = code.trim().to_uppercase();
        if code.is_empty() {
            return;
        }
        self.manager_run(
            Work::Rejoin,
            move |ask, client| {
                ask.copy_fits()?;
                ask.with(|here| client.rejoin(&ask.token, here, &code))
            },
            |this, got: Result<Room, String>, _| match got {
                Ok(_) => this.manager.dialog = None,
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Whether a start of F1 Manager 2024 is the room's: a new career waits for its game, or this launcher is in a
    /// room.
    pub(crate) fn manager_starting(&self) -> bool {
        self.manager.pending.is_some() || self.manager.view.room.is_some()
    }

    /// The game started for the room: the module keeps the session and the bridge until it closes.
    pub(crate) fn manager_started(&mut self) {
        self.manager.playing = true;
    }

    /// The game the launcher started for the room closed: the bridge stops, the career's newest save goes into the
    /// room's slot, and the player's own autosave comes back, off the UI thread.
    pub(crate) fn manager_game_closed(&mut self, cx: &mut Context<Self>) {
        self.manager_born_closed(cx);
        let relaunch = self.manager.relaunch.take();
        if relaunch.is_some() {
            self.manager.start.starts_again(Instant::now());
        }
        if !std::mem::take(&mut self.manager.playing) {
            return;
        }
        let root = self.store.root.clone();
        let over = cx.background_executor().spawn(async move { session_over(&root) });
        let Some(handle) = relaunch else {
            over.detach();
            return;
        };
        cx.spawn(async move |this, cx| {
            over.await;
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| s.manager_play_room(window, cx)).ok();
                })
                .ok();
        })
        .detach();
    }
}

/// Gets the room ready before the launcher starts F1 Manager 2024 for it from the data folder `root` in the copy
/// `copy`, off the UI thread: exactly the room's addons on for the session, the room's save synced and in the list the
/// game reads at start, the player's own autosave kept aside, and the in-game page's bridge; a module that runs live
/// sessions may ask for the copy's native grant until [`session_over`]. Refused, before anything changes, when a room
/// addon isn't installed at the room's version. A host's start gives the launcher of a player who just joined
/// [`LAUNCHER_WAIT`] to answer, and `say` hears whom it waits for.
pub(crate) fn before_start(
    root: &Path,
    copy: &Path,
    intent: Option<&mp::launch::LaunchIntent>,
    token: Option<&str>,
    say: impl FnMut(Option<String>),
) -> Result<(), NotStarted> {
    if saves::game_running() {
        return Err(tr("F1 Manager 2024 is already open. Close it, then press Play.")
            .to_owned()
            .into());
    }
    super::copy_check::check(root, copy)?;
    let client = mp::loaded();
    if let Some(c) = client
        .as_ref()
        .filter(|c| c.room().is_some_and(|r| r.team.is_some()))
        && let Some(report) = mp::report::of(root, Some(copy))
    {
        if let Some(unfit) = report.unfit() {
            note(&format!("play: F1 Manager 2024: multiplayer: refused: {unfit:?}"));
            return Err(super::copy_check::unfit_text(&unfit).into());
        }
        // The room's start waits for every seated game's report, this one's too: it goes now, so a start right
        // after a room opens doesn't race the page's own report.
        let here = Here::read(root, &saves_folder()?, Some(copy));
        if let Err(e) = c.live_report(&here, &report) {
            note(&format!(
                "play: F1 Manager 2024: multiplayer: the live-ready check didn't reach the room: {e}"
            ));
        }
    }
    if let Some(c) = client.as_ref().filter(|c| c.room().is_some_and(|r| r.host)) {
        let faults: Vec<String> = c
            .live()
            .live
            .iter()
            .flat_map(mp::LivePage::faults)
            .map(|(m, fault)| fault_text(&m.name, &fault))
            .collect();
        if !faults.is_empty() {
            return Err(faults.join(" ").into());
        }
    }
    let room = client.as_ref().and_then(|c| c.room());
    let mut kept: Vec<AddonAt> = room.as_ref().map(|r| r.played_set().to_vec()).unwrap_or_default();
    if kept.is_empty()
        && let (Some(c), Some(r), Some(t)) = (client.as_ref(), room.as_ref(), token)
        && r.room_addons
        && !r.host
        && r.career.is_some()
    {
        let here = Here::read(root, &saves_folder()?, Some(copy));
        kept = c
            .room_addons(t, &here, None)
            .map_err(|e| format!("{}: {}", tr("Couldn't read the room's addons"), sentence(&e)))?
            .addons;
    }
    let first = client
        .as_ref()
        .filter(|c| goes_on_in_room(intent, || c.one_start()));
    let host = room.as_ref().is_some_and(|r| r.host);
    let set = match first {
        // The room's starts play its addons in this order.
        Some(_) => {
            let mut own: Vec<AddonAt> = Here::read(root, &saves_folder()?, Some(copy))
                .addons
                .into_iter()
                .map(|(id, version)| AddonAt { id, version })
                .collect();
            own.sort_by(|a, b| a.id.cmp(&b.id));
            Some(own)
        }
        None => mp::session_set(&kept, host, || {
            client.as_ref()?.room_states(token?, room.as_ref()?)
        }),
    };
    if set.is_none() && room.is_some() {
        note("play: F1 Manager 2024: multiplayer: the room's addons aren't known; the player's own stay on");
    }
    if let Some(set) = set {
        if room.as_ref().is_some_and(can_update_addons) {
            let missing = mp::missing_room_addons(root, &set);
            let name = |id: &str| listed_name(root, id);
            let own = Here::read(root, &saves_folder()?, Some(copy)).addons;
            let on = |id: &str| own.iter().any(|(own, _)| own == id);
            let season = super::manager_addons::season_dropped(&set, on);
            if let Some(why) = super::manager_addons::host_lacks(&missing, season, name) {
                note(&format!(
                    "play: F1 Manager 2024: multiplayer: refused: {missing:?}"
                ));
                return Err(why.into());
            }
        }
        for line in mp::play_room_set(root, &set, swofty_core::catalog::now_secs())? {
            note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
        }
        mp::play_room_tracks(root, room.as_ref())?;
    }
    if let (Some(c), Some(t)) = (client.as_ref(), token)
        && c.room().is_some()
    {
        swofty_core::games::f1_manager_24::tracks::ids::settle(root);
        c.live_start(t, &Here::read(root, &saves_folder()?, Some(copy)))
            .map_err(|e| sentence(&e))?;
    }
    if let (Some(c), Some(i)) = (client.as_ref(), intent) {
        let token = token.ok_or_else(|| tr("Sign in to play multiplayer.").to_owned())?;
        let here = Here::read(root, &saves_folder()?, Some(copy));
        set_intent(
            &ClientSteps {
                client: c,
                token,
                here: &here,
            },
            i,
        )?;
    }
    if let Some(c) = &client {
        let me = room
            .as_ref()
            .and_then(|r| r.members.iter().find(|m| m.user == r.user))
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let since = Instant::now();
        let left = wait_for_launchers(
            || c.live_silent(),
            || {
                std::thread::sleep(LAUNCHER_LOOK);
                since.elapsed() < LAUNCHER_WAIT
            },
            say,
        );
        if !left.is_empty() {
            note(&format!(
                "play: F1 Manager 2024: multiplayer: starting without a live report from {}",
                left.join(", ")
            ));
        }
        let lines = c.session_start(copy).map_err(|e| {
            note(&format!(
                "play: F1 Manager 2024: multiplayer: the room's start was refused: {e}"
            ));
            let mut refused = refused_start(&e, &me);
            refused.why = name_ue4ss(refused.why, Some(copy));
            refused
        })?;
        for line in lines {
            note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
        }
    }
    if let Some(c) = first {
        match c.arm_first_start(copy) {
            Ok(()) => note(
                "play: F1 Manager 2024: multiplayer: one start: the game goes on in the room once it made the career",
            ),
            Err(e) => note(&format!(
                "play: F1 Manager 2024: multiplayer: one start: not for this start, it starts again: {e}"
            )),
        }
    }
    Ok(())
}

/// The addon `id`'s name in the catalog the launcher last saved under `root`.
fn listed_name(root: &Path, id: &str) -> Option<String> {
    let saved = swofty_core::games::def(GameId::F1Manager24)
        .addons?
        .feed(root)
        .cached()?;
    saved.into_iter().find(|a| a.id == id).map(|a| a.name)
}

/// Whether the start for `intent` makes a room's career in a game that goes on in the room: `one_start` says whether the
/// module does that, and is asked only for a new career. Any other start is what it always was.
pub(super) fn goes_on_in_room(
    intent: Option<&mp::launch::LaunchIntent>,
    one_start: impl FnOnce() -> bool,
) -> bool {
    matches!(intent, Some(mp::launch::LaunchIntent::Create { .. })) && one_start()
}

/// What the launcher asks of the module to hand the game its launch intent.
pub(super) trait IntentSteps {
    fn has_room(&self) -> bool;
    fn live_start(&self) -> Result<(), String>;
    fn set_intent(&self, intent: &mp::launch::LaunchIntent) -> Result<(), String>;
}

struct ClientSteps<'a> {
    client: &'a Client,
    token: &'a str,
    here: &'a Here,
}

impl IntentSteps for ClientSteps<'_> {
    fn has_room(&self) -> bool {
        self.client.room().is_some()
    }

    fn live_start(&self) -> Result<(), String> {
        self.client.live_start(self.token, self.here)
    }

    fn set_intent(&self, intent: &mp::launch::LaunchIntent) -> Result<(), String> {
        self.client.set_launch_intent(intent)
    }
}

/// Sets the launch intent. A create has no room yet, and the module answers the launch ops only while its watcher runs
/// (it idles without a room), so the watcher starts first.
pub(super) fn set_intent(steps: &impl IntentSteps, intent: &mp::launch::LaunchIntent) -> Result<(), String> {
    if !steps.has_room() {
        steps.live_start().map_err(|e| sentence(&e))?;
    }
    steps.set_intent(intent).map_err(|e| sentence(&e))
}

/// After the game closed, or a start that didn't start it: the bridge stops, the room's session ends and the player's
/// own addons come back on.
pub(crate) fn session_over(root: &Path) {
    let mut lines = mp::loaded().map(|c| c.session_exited()).unwrap_or_default();
    lines.extend(mp::play_own(root, true, swofty_core::catalog::now_secs()));
    for line in lines {
        note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
    }
}
