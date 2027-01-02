//! Career rooms: the player's saved 2-player careers, what the Co-op page asks the room server for, and what a
//! career room's page says. Pure: the pages draw what these functions return.

use std::time::{Duration, Instant};

use serde_json::Value;
use swofty_core::online::multiplayer::types::{
    Career, CareerKind, CareerMember, MemberStage, MemberState, Phase, RoomInfo, RoomMode, RoomSettings,
    SessionState, SessionStep, SetCandidate, StepState,
};
use swofty_i18n::{tr, trf};

use super::live_room::wait_left;
use super::model::{JoinStep, OwnFix, fit_room_name, repeats};

/// How often the saved careers are read again while the page shows.
pub(super) const CAREERS_EVERY: Duration = Duration::from_secs(30);
/// How long an answer that career rooms aren't there stands before the page asks again.
pub(super) const CAREERS_RETRY: Duration = Duration::from_secs(60);

/// Which career a career room plays, as the Co-op page asks for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Pick {
    #[default]
    New,
    Saved(String),
}

/// The room a host opens after their career room is over.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Again {
    Continue(String),
    Start(RoomSettings),
}

/// How a session module from before career rooms answers the request for the careers. Every published module
/// words a request it doesn't have this way.
const NO_SUCH_REQUEST: &str = "has no op";

/// Whether the Co-op page offers career rooms: only with a session module that knows them, as an older one
/// drops the room's mode and opens a race room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offer {
    /// Nothing says yet that the session module knows career rooms: the careers haven't read, or the read
    /// failed.
    Unknown,
    /// The session module is from before career rooms.
    Outdated,
    Ready,
}

/// What the Co-op page shows where its careers go.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Listing<'a> {
    /// The first read hasn't answered yet.
    Loading,
    /// The session module is from before career rooms, so there is nothing to read them with.
    Outdated,
    /// The read was refused or failed with nothing listed: its sentence stands where the list would.
    Refused(&'a str),
    Empty,
    Careers(&'a [Career]),
}

/// The player's saved careers as the page last read them, and the career room the page last asked for.
#[derive(Debug, Default)]
pub(crate) struct Careers {
    /// Whether the careers read: `None` until the first answer, `Some(false)` from a session module or a room
    /// server that doesn't list them, or that refuses this account.
    pub(super) supported: Option<bool>,
    pub(super) list: Vec<Career>,
    /// Why the last read or delete failed.
    pub(super) error: Option<String>,
    pub(super) polling: bool,
    /// The read that is out was asked for before a career was deleted, so its answer may still list it.
    pub(super) outrun: bool,
    pub(super) at: Option<Instant>,
    /// The career being deleted.
    pub(super) deleting: Option<String>,
    /// The career the page last asked a room for.
    pub(super) pick: Pick,
    /// The career room this launcher is in had no career when it was first seen, so its career is a new one.
    pub(super) began_new: bool,
    /// The career of the room this launcher is in, as last seen.
    pub(super) room_career: Option<String>,
    /// The page asked for a career room that hasn't opened yet.
    pub(super) asked: bool,
    /// What the new career's room was opened with, for another room after it.
    pub(super) opened: Option<RoomSettings>,
    /// The room server's words for refusing the career room or the delete the page last asked for.
    pub(super) refused: Option<String>,
    /// The sign-in the careers were read for.
    pub(super) account: Option<String>,
    /// The saved career whose season addons go into its set before its room opens.
    pub(super) preparing: Option<String>,
    /// The career a profile's Continue in Co-op asked the page to show, marked in the list while it lists it.
    pub(super) focus: Option<String>,
}

impl Careers {
    /// Whether the careers have read at least once.
    pub(crate) fn available(&self) -> bool {
        self.supported == Some(true)
    }

    /// Whether the page offers career rooms. A session module that read the careers once knows them for as
    /// long as the launcher runs.
    pub(crate) fn offer(&self) -> Offer {
        match (self.supported, &self.error) {
            (Some(true), _) => Offer::Ready,
            (_, Some(why)) if why.contains(NO_SUCH_REQUEST) => Offer::Outdated,
            _ => Offer::Unknown,
        }
    }

    /// Keeps the careers for the sign-in `token` only: after a sign-out, or with another account signed in,
    /// they start from nothing, so no account sees another's careers or what the server told it. True when
    /// they were forgotten.
    pub(crate) fn belongs_to(&mut self, token: Option<&str>) -> bool {
        if self.account.as_deref() == token {
            return false;
        }
        *self = Self {
            account: token.map(str::to_owned),
            ..Self::default()
        };
        true
    }

    /// Whether an answer asked for with the sign-in `token` is still this account's to take.
    pub(crate) fn is_for(&self, token: &str) -> bool {
        self.account.as_deref() == Some(token)
    }

    /// Forgets the career a profile asked to show once the careers have read without it.
    pub(super) fn settle_focus(&mut self) {
        let keep = match self.listing() {
            Listing::Loading => true,
            Listing::Careers(list) => self
                .focus
                .as_ref()
                .is_some_and(|id| list.iter().any(|c| &c.career_id == id)),
            _ => false,
        };
        if !keep {
            self.focus = None;
        }
    }

    /// What the page shows where its careers go: the careers once any are listed, else why there are none.
    pub(crate) fn listing(&self) -> Listing<'_> {
        if !self.list.is_empty() {
            return Listing::Careers(&self.list);
        }
        match (&self.error, self.supported) {
            (Some(_), _) if self.offer() == Offer::Outdated => Listing::Outdated,
            (Some(why), _) => Listing::Refused(why),
            (None, None) => Listing::Loading,
            (None, Some(_)) => Listing::Empty,
        }
    }

    /// Whether the room with `code` has one of the listed careers open.
    pub(super) fn in_room(&self, code: &str) -> bool {
        self.list
            .iter()
            .any(|c| c.room.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(code)))
    }

    /// Reads the saved careers again at once.
    pub(super) fn refresh(&mut self) {
        self.at = None;
    }

    pub(super) fn due(&self, now: Instant) -> bool {
        let every = if self.available() {
            CAREERS_EVERY
        } else {
            CAREERS_RETRY
        };
        !self.polling && super::state::due(self.at, every, now)
    }

    /// Takes a read of the saved careers. An error before any list was read stands where the list would; one
    /// after it keeps the list shown and says why. A read a delete has outrun is dropped and asked again, as
    /// it may list the career that is gone.
    pub(super) fn took(&mut self, result: Result<Vec<Career>, String>, now: Instant) {
        self.polling = false;
        if std::mem::take(&mut self.outrun) {
            self.refresh();
            return;
        }
        self.at = Some(now);
        match result {
            Ok(list) => {
                self.supported = Some(true);
                self.list = list;
                self.error = None;
            }
            Err(e) => {
                if !self.available() {
                    self.supported = Some(false);
                }
                self.error = Some(e);
            }
        }
    }

    /// The settings of the room that plays `pick`: private, for two, named `name`, and naming the saved career
    /// it continues. `None` for a saved career that isn't listed or that a room has open, and for any career
    /// until the session module is known to open career rooms.
    pub(crate) fn settings(&self, name: String, pick: &Pick) -> Option<RoomSettings> {
        if self.offer() != Offer::Ready {
            return None;
        }
        let career = match pick {
            Pick::New => None,
            Pick::Saved(id) => Some(self.find(id).filter(|c| pickable(c))?.career_id.clone()),
        };
        Some(RoomSettings::career(Some(name), career))
    }

    /// The settings of the room that starts a new career of `kind` with `setup`, its set made from
    /// `candidates`. `None` until the session module is known to open career rooms.
    pub(crate) fn new_settings(
        &self,
        name: String,
        kind: CareerKind,
        setup: Option<Value>,
        candidates: Vec<SetCandidate>,
    ) -> Option<RoomSettings> {
        (self.offer() == Offer::Ready).then(|| RoomSettings::new_career(Some(name), kind, setup, candidates))
    }

    /// The page starts a room: one it creates with `settings`, or one it joins. A career room it creates is
    /// followed until it opens.
    pub(super) fn asks(&mut self, settings: Option<&RoomSettings>) {
        let career = settings.filter(|s| s.mode == RoomMode::Career);
        self.asked = career.is_some();
        if let Some(settings) = career {
            self.pick = settings.career_id.clone().map_or(Pick::New, Pick::Saved);
        }
        self.opened = career.filter(|s| s.career_id.is_none()).cloned();
        self.refused = None;
    }

    /// The room server's sentence when it turned away the career room the page asked for, before the room
    /// opened: the career is open in another room by now, isn't the player's to continue, or the account has
    /// no access. The page shows it over its careers, where the player picks again, instead of a room page for
    /// a room that never was.
    pub(super) fn turned_away(&self, state: &SessionState) -> Option<String> {
        if !self.asked || state.room.is_some() || !matches!(state.phase, Phase::Failed(_)) {
            return None;
        }
        state
            .steps
            .iter()
            .filter(|s| s.state == StepState::Failed)
            .find_map(|s| {
                s.problem
                    .as_ref()
                    .filter(|p| (s.id == "room" && p.code == REQUEST_REFUSED) || p.code == ADDON_NOT_ALLOWED)
            })
            .map(|p| p.text.clone())
    }

    /// Takes the server's refusal of the career room the page asked for, and reads the careers again: the
    /// one it was for shows the room that has it open.
    pub(super) fn refuse(&mut self, why: String) {
        self.asked = false;
        self.refused = Some(why);
        self.refresh();
    }

    /// Starts deleting a career. False while another delete runs.
    pub(super) fn begin_delete(&mut self, id: &str) -> bool {
        if self.deleting.is_some() {
            return false;
        }
        self.deleting = Some(id.to_owned());
        self.error = None;
        self.refused = None;
        true
    }

    /// Takes the answer to a delete: the career leaves the list, also for a read that is still out, or the
    /// server's refusal shows over the careers until the player asks for something else, whatever the next
    /// read answers.
    pub(super) fn deleted(&mut self, id: &str, result: Result<(), String>) {
        self.deleting = None;
        match result {
            Ok(()) => {
                self.list.retain(|c| c.career_id != id);
                self.outrun = self.polling;
                self.refresh();
            }
            Err(e) => self.refused = Some(e),
        }
    }

    /// Follows the room this launcher is in: whether its career is a new one. A career the room gains or loses
    /// reads the saved careers again.
    pub(super) fn saw(&mut self, state: &SessionState) {
        if state.room.is_some() {
            self.asked = false;
        }
        let Some(room) = state.room.as_ref().filter(|r| r.is_career()) else {
            return;
        };
        if room.career_id.is_none() {
            self.began_new = true;
        }
        if room.career_id != self.room_career {
            self.room_career.clone_from(&room.career_id);
            self.refresh();
        }
        if state.phase.is_over() {
            self.freed(&room.code);
        }
    }

    /// The room with `code` is over: the career it had open can be continued, also before the next read says so.
    fn freed(&mut self, code: &str) {
        let held = self.list.iter_mut().filter(|c| c.room.as_deref() == Some(code));
        let mut any = false;
        for career in held {
            career.room = None;
            career.room_host = None;
            career.room_held = false;
            any = true;
        }
        if any {
            self.outrun = self.polling;
            self.refresh();
        }
    }

    /// What opens another room for the career of the host's room that is over: the saved career, or the new one
    /// it never got to, started with the same settings. `None` where the Co-op page is the way on.
    pub(crate) fn again(&self, state: &SessionState) -> Option<Again> {
        let room = state.room.as_ref().filter(|r| r.is_career())?;
        if !state.host || !state.phase.is_over() || self.offer() != Offer::Ready {
            return None;
        }
        match &room.career_id {
            Some(id) => self
                .find(id)
                .filter(|c| pickable(c))
                .map(|c| Again::Continue(c.career_id.clone())),
            None => self.opened.clone().map(Again::Start),
        }
    }

    /// The room was left.
    pub(super) fn left(&mut self) {
        self.asked = false;
        self.began_new = false;
        self.room_career = None;
        self.opened = None;
        self.refresh();
    }

    /// The saved career with `id`.
    pub(crate) fn find(&self, id: &str) -> Option<&Career> {
        self.list.iter().find(|c| c.career_id == id)
    }
}

/// The code of a room step the room server refused outright, with its own sentence.
const REQUEST_REFUSED: &str = "request_refused";
/// The code of an addons step whose career the room server refused for an addon that isn't marked for Co-op,
/// with its own sentence.
const ADDON_NOT_ALLOWED: &str = "coop_addon_not_allowed";

/// Whether a new room can continue `career`: not while a room has it open, as a career is played in one room
/// at a time and the room server refuses a second.
pub(crate) fn pickable(career: &Career) -> bool {
    career.room.is_none()
}

/// A room that has a career open while this launcher isn't in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Elsewhere {
    pub(crate) code: String,
    /// The player hosts it, so they go back to it as its host.
    pub(crate) mine: bool,
    /// It only waits for another player who lost the connection, and closes if they stay away.
    pub(crate) held: bool,
    /// What the career's card says of the room.
    pub(crate) line: String,
}

/// The room to join for `career`, for the player with the user id `me`. Nothing for the room this launcher is in
/// (`own`), whose card opens it. A server that doesn't say who hosts it leaves only its code.
pub(crate) fn open_elsewhere(career: &Career, own: bool, me: Option<&str>) -> Option<Elsewhere> {
    let code = career.room.clone().filter(|_| !own)?;
    let host = career.room_host.as_ref();
    let mine = host.is_some_and(|h| Some(h.user_id.as_str()) == me);
    let held = career.room_held && !mine && host.is_some();
    let line = match host {
        None => trf!("Open in room {code}", code = code),
        Some(_) if mine => trf!("Your room {code}", code = code),
        Some(h) if held => trf!("{host} lost connection; the room frees up shortly", host = h.name),
        Some(h) => trf!("In {host}'s room {code}", host = h.name, code = code),
    };
    Some(Elsewhere {
        code,
        mine,
        held,
        line,
    })
}

/// What the Co-op page says in place of its careers with a session module from before career rooms: a headline and
/// what to do, which is as sure as `own`.
pub(crate) fn outdated_lines(own: OwnFix) -> [&'static str; 2] {
    let fix = match own {
        OwnFix::Restart => tr("Restart the launcher to update it."),
        OwnFix::UpdateLauncher => tr("Update the launcher."),
        OwnFix::RestartMayHelp => tr("Restarting the launcher may help."),
        OwnFix::Nothing => tr("Restarting or updating the launcher may help."),
    };
    [tr("Co-op needs a newer session module"), fix]
}

/// The name of the room a player's career is played in: theirs, or "Co-op career" while their name isn't
/// known. Only the two players see it, as the room is private. In English in every language, as the room
/// server gets it.
pub(crate) fn coop_room_name(player: Option<&str>) -> String {
    let nameless = || "Co-op career".to_owned();
    player.map_or_else(nameless, |name| {
        fit_room_name(name, |n| format!("{n}'s career"), nameless)
    })
}

/// The other member of `career`: its partner for the player who started it, and the player who started it for
/// its partner.
pub(crate) fn partner(career: &Career) -> Option<&CareerMember> {
    if career.members.len() < 2 {
        return None;
    }
    let mut others = career
        .members
        .iter()
        .filter(|m| (m.user_id == career.owner) != career.owned);
    match (others.next(), others.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// Who a saved career is with: the other member, or every member when the list doesn't tell which one that is.
pub(crate) fn career_title(career: &Career) -> String {
    if let Some(partner) = partner(career) {
        return trf!("With {partner}", partner = partner.name);
    }
    if career.members.len() < 2 {
        return tr("No partner yet").to_owned();
    }
    let names: Vec<&str> = career.members.iter().map(|m| m.name.as_str()).collect();
    names.join(" & ")
}

/// What the delete prompt asks for `career`.
pub(crate) fn delete_question(career: &Career) -> String {
    match partner(career) {
        Some(partner) => trf!("Delete the career with {partner}?", partner = partner.name),
        None => tr("Delete this career?").to_owned(),
    }
}

/// What the delete prompt warns of: the save goes for the partner too.
pub(crate) fn delete_warning(career: &Career) -> String {
    match partner(career) {
        Some(partner) => trf!(
            "Its save is deleted for you and {partner}, and can't be restored.",
            partner = partner.name
        ),
        None => tr("Its save is deleted and can't be restored.").to_owned(),
    }
}

/// A saved career's second line: the room that has it open, first as that is why it can't be picked, then its
/// kind when the server names it, its save and when it was last played (`now` in Unix seconds).
pub(crate) fn career_meta(career: &Career, now: u64) -> String {
    let mut parts = Vec::new();
    if let Some(code) = &career.room {
        parts.push(trf!("Open in room {code}", code = code));
    }
    parts.extend(super::career_set::career_kind_line(career));
    parts.extend(super::career_set::career_set_line(career));
    if career.version > 0 {
        parts.push(trf!("Save {version}", version = career.version));
    }
    if career.updated_at > 0 {
        let when = crate::ui::format::ago(now.saturating_sub(career.updated_at) as f64);
        parts.push(trf!("Played {when}", when = when));
    }
    parts.join(" \u{00b7} ")
}

/// Whether `state` is a career room's.
pub(crate) fn is_career(state: &SessionState) -> bool {
    state.room.as_ref().is_some_and(RoomInfo::is_career)
}

/// Which career a career room plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CareerNow {
    /// A new one that the host hasn't created in the game yet.
    New,
    /// A new one, created in this room.
    Created(String),
    /// A saved one.
    Continuing(String),
}

impl CareerNow {
    /// From the room's career and whether the room was seen without one.
    pub(crate) fn of(career_id: Option<&str>, began_new: bool) -> Self {
        match career_id {
            None => Self::New,
            Some(id) if began_new => Self::Created(id.to_owned()),
            Some(id) => Self::Continuing(id.to_owned()),
        }
    }

    pub(crate) fn id(&self) -> Option<&str> {
        match self {
            Self::New => None,
            Self::Created(id) | Self::Continuing(id) => Some(id.as_str()),
        }
    }

    pub(crate) fn title(&self) -> &'static str {
        match self {
            Self::New | Self::Created(_) => tr("New career"),
            Self::Continuing(_) => tr("Continuing a saved career"),
        }
    }

    /// Where the career stands. A saved career that the saved careers list (`listed`) is told by who it is with
    /// there, and otherwise by its id. Who creates a new one is the session's wait to say.
    pub(crate) fn detail(&self, listed: bool) -> Option<String> {
        match self {
            Self::New => Some(tr("Not created yet").to_owned()),
            Self::Created(_) => Some(tr("Created in this room").to_owned()),
            Self::Continuing(_) if listed => None,
            Self::Continuing(id) => Some(trf!("Career ID {id}", id = id)),
        }
    }
}

/// What a career room's player does in F1 25's Two Player Career: the host creates the room's career or
/// continues it, and the partner joins it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Creates,
    Continues,
    Joins,
}

impl Part {
    /// `created` is that the room has its career.
    pub(crate) fn of(host: bool, created: bool) -> Self {
        match (host, created) {
            (true, false) => Self::Creates,
            (true, true) => Self::Continues,
            (false, _) => Self::Joins,
        }
    }
}

/// What to do when F1 25 didn't open Two Player Career by itself: it stays on its main menu then, where the
/// player opens the mode.
pub(crate) fn career_by_hand() -> &'static str {
    tr("If F1 25 stays on its main menu, open Career > Two Player Career.")
}

/// How the host gets through the new career wizard. It asks for a friend to add, whom the room brings instead, and
/// the career exists only once the last page is confirmed.
fn wizard_skip() -> &'static str {
    tr(
        "At \"Add Friend to Game\" choose Skip, then confirm to the end. Your partner joins by themselves once you're in the lobby.",
    )
}

/// The same for the partner, who is often talking to the host.
fn host_wizard_skip() -> &'static str {
    tr("They need to choose Skip at \"Add Friend to Game\" and confirm to the end.")
}

/// What a player does in F1 25 once a career room has started it, as the room page lists it while the game is
/// on its way. The game opens Two Player Career by itself: the new career wizard for a host whose room has no
/// career yet, and the careers with the room's one for anyone else, a partner's once the room has its career.
/// Once the game is up the session's wait says it ([`career_doing`]).
pub(crate) fn career_steps(host: bool, now: &CareerNow) -> Vec<JoinStep> {
    let step = |title: &str, detail: &str| JoinStep {
        title: title.to_owned(),
        detail: detail.to_owned(),
    };
    let created = now.id().is_some();
    let wait = tr("Wait for F1 25");
    let card = tr("Press the career's card");
    match Part::of(host, created) {
        Part::Creates => vec![
            step(
                wait,
                tr("It starts for the room and opens the new career wizard by itself."),
            ),
            step(tr("Create the career"), wizard_skip()),
        ],
        Part::Continues => vec![
            step(
                wait,
                tr(
                    "It starts for the room and opens Two Player Career by itself, with this career selected.",
                ),
            ),
            step(card, tr("Then wait in its lobby until your partner joins.")),
        ],
        Part::Joins => vec![
            step(
                wait,
                if created {
                    tr("It starts for the room and opens Two Player Career by itself.")
                } else {
                    tr(
                        "It starts for the room, and opens Two Player Career once the host has created the career.",
                    )
                },
            ),
            step(card, tr("Then make your driver if F1 25 asks.")),
        ],
    }
}

/// What the Co-op page's join popup says the game does: it opens the mode by itself, where the player joins
/// the career.
pub(crate) fn career_code_hint() -> &'static str {
    tr(
        "F1 25 starts for the room and opens Two Player Career by itself. Press the career's card there, then make your driver if F1 25 asks.",
    )
}

/// A step's title in a career room, where it differs from a race room's: every player gets the career's addons,
/// not the host's, and the game is in the room's session once it is in the career. The title names where the
/// step ends, as the session's wait says how to get there.
pub(crate) fn career_step_title(id: &str) -> Option<&'static str> {
    match id {
        "addons" => Some(tr("Get the career's addons")),
        "lobby" => Some(tr("Enter the career")),
        _ => None,
    }
}

/// How the session's wait ends while the partner waits for the host's game.
const WAIT_HOST: [&str; 2] = [" to open the lobby", " to create the career"];
/// The session's wait while the host's game takes the room, before its player has anything to do there.
const WAIT_SETUP: &str = "setting F1 25 up for the career room";

fn waits_for_the_host(wait: &str) -> bool {
    let wait = wait.trim().trim_end_matches('.');
    WAIT_HOST.iter().any(|end| wait.ends_with(end))
}

/// Whether a career room's `wait` is the partner's wait for the host. The host waits for no host, whatever its
/// wait ends with.
fn partner_waits(wait: &str, state: &SessionState) -> bool {
    !state.host && waits_for_the_host(wait)
}

/// What a career room's build step says while the partner waits for the host's career, and the lines under it: the
/// host takes minutes to create one, and the partner's game starts only once the host is in it.
pub(crate) fn partner_wait(
    id: &str,
    wait: Option<&str>,
    state: &SessionState,
) -> Option<(String, Vec<&'static str>)> {
    let waits = id == "build" && is_career(state) && wait.is_some_and(|w| partner_waits(w, state));
    let host = &state.members.iter().filter(|_| waits).find(|m| m.host)?.name;
    let created = state.room.as_ref().is_some_and(|r| r.career_id.is_some());
    let title = if created {
        trf!("{host} is opening the career", host = host)
    } else {
        trf!("{host} is creating the career", host = host)
    };
    let after = tr("Your F1 25 starts by itself after that, please stay in the room.");
    let wizard = (!created).then(host_wizard_skip);
    Some((title, wizard.into_iter().chain([after]).collect()))
}

/// Whether a career room's `wait` on its lobby step is for its player to act in F1 25: the game is up on its
/// own menus, out of the room's session, and the session neither sets it up nor waits for the host. Told by
/// where the game is and not by the wait's words, which are the session module's and change with it.
fn asks_the_player(wait: &str, state: &SessionState) -> bool {
    let on_menus = state
        .game
        .as_ref()
        .is_some_and(|g| !g.in_session && g.cover.is_none());
    let active = state
        .steps
        .iter()
        .any(|s| s.id == "lobby" && s.state == StepState::Active);
    active && on_menus && !partner_waits(wait, state) && !repeats(wait, WAIT_SETUP)
}

/// What a career room's step is doing, where it differs from a race room's. `wait` is the session's own line
/// for the step. On the lobby step it says what the player does in the game or who the room waits for, so it
/// is the step's live status, and so is a partner's wait for the host before their game starts.
pub(crate) fn career_doing(id: &str, state: StepState, wait: Option<&str>) -> Option<String> {
    match (id, state) {
        ("addons", _) => Some(tr("Getting the career's addons").to_owned()),
        ("lobby", StepState::Done) => Some(tr("In Two Player Career").to_owned()),
        ("lobby", _) => Some(wait.map_or_else(
            || tr("Getting F1 25 ready for the career").to_owned(),
            str::to_owned,
        )),
        ("build", StepState::Active) => wait.filter(|w| waits_for_the_host(w)).map(str::to_owned),
        _ => None,
    }
}

/// What the page adds under a career room's `wait` on its lobby step, so the two read as one instruction.
/// Under a wait for the player: what F1 25 opens by itself and what the player does there, the host's wait for
/// the partner, and what to do if the game stays on its main menu. A game that has been in the career (`back`)
/// opens nothing again, and one that goes back to its main menu leaves the room, so the lines say where the
/// mode is instead. Under a wait for the host: what follows it.
pub(crate) fn career_wait_lines(
    id: &str,
    wait: Option<&str>,
    state: &SessionState,
    back: bool,
) -> Vec<&'static str> {
    let Some(wait) = wait.filter(|_| id == "lobby") else {
        return Vec::new();
    };
    let created = state.room.as_ref().is_some_and(|r| r.career_id.is_some());
    if partner_waits(wait, state) {
        let after = if back {
            tr("You join the career in F1 25 after that.")
        } else {
            tr("F1 25 opens Two Player Career by itself after that.")
        };
        let wizard = (!created).then(host_wizard_skip);
        return wizard.into_iter().chain([after]).collect();
    }
    if !asks_the_player(wait, state) {
        return Vec::new();
    }
    let part = Part::of(state.host, created);
    let mut lines = vec![match (part, back) {
        (Part::Creates, false) => tr("F1 25 opens the new career wizard by itself: create the career there."),
        (Part::Continues, false) => {
            tr("F1 25 opens Two Player Career by itself, with this career selected: press its card.")
        }
        (Part::Joins, false) => tr(
            "F1 25 opens Two Player Career by itself: press the career's card, then make your driver if F1 25 asks.",
        ),
        (Part::Creates, true) => tr("Two Player Career is under Career: create the career there."),
        (Part::Continues | Part::Joins, true) => {
            tr("Two Player Career is under Career: press the career's card there.")
        }
    }];
    match part {
        Part::Creates => lines.push(wizard_skip()),
        Part::Continues => lines.push(tr("Wait in the career's lobby until your partner joins.")),
        Part::Joins => {}
    }
    if !back {
        lines.push(career_by_hand());
    }
    lines
}

/// A member's word in a career room. A game in the room's session is in the career, or in the game's mode
/// while the room has no career yet (`created`). Out of it the word says only whether F1 25 is open, where a
/// race room's speaks of starting and loading: a partner's game starts once the host is in the career, and a
/// game sits on its menus for as long as its player takes.
pub(crate) fn career_member_word(m: &MemberState, created: bool) -> Option<&'static str> {
    if !m.connected {
        return None;
    }
    Some(match m.stage? {
        MemberStage::InLobby if created => tr("In the career"),
        MemberStage::InLobby => tr("In Two Player Career"),
        MemberStage::Loading => tr("In F1 25"),
        MemberStage::Starting => tr("Not in F1 25 yet"),
    })
}

/// What a career room says of a player whose launcher lost the room, while the room waits for it. `now` is in Unix
/// seconds.
pub(crate) fn career_lost_word(m: &MemberState, now: u64) -> Option<String> {
    if m.connected {
        return None;
    }
    let time = wait_left(m.lost_until, now)?;
    Some(trf!("Lost the connection. Waiting for them, {time}", time = time))
}

/// Whether a career room waits for a player's launcher, so its page counts down. It goes on for a moment after the
/// wait, so the last line drawn isn't a wait.
pub(crate) fn career_waits(state: &SessionState, now: u64) -> bool {
    let lost = |m: &MemberState| !m.connected && m.lost_until.is_some_and(|until| until + 2 > now);
    is_career(state) && !state.phase.is_over() && state.members.iter().any(lost)
}

/// Whether a career room's step list leaves `step` out: the race step, which only a host's race button moves,
/// unless it carries a problem.
pub(crate) fn skips_step(step: &SessionStep) -> bool {
    step.id == "race" && step.state != StepState::Failed && !step.warns()
}

/// Whether a career room's step shows the session's own line. The lobby step's line is the session's wait,
/// which says what to do in the game. A line about a LAN lobby is a race room's, which a career room's game
/// never shows, so it stays only with what stopped the step or what it warns of.
pub(crate) fn keeps_detail(step: &SessionStep) -> bool {
    step.id != "lobby"
        || step.state == StepState::Failed
        || step.warns()
        || step.detail.as_deref().is_none_or(|d| !d.contains("LAN"))
}

/// Whether what the player does in F1 25 is still ahead: the session hasn't reached its lobby step, from
/// where its own wait says what to do. A session without steps is told by its phase.
fn game_ahead(state: &SessionState) -> bool {
    match state.steps.iter().find(|s| s.id == "lobby") {
        Some(step) => matches!(step.state, StepState::Pending | StepState::Unknown),
        None => !matches!(state.phase, Phase::InLobby | Phase::Racing),
    }
}

/// What a career room's page says about its career.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CareerCard {
    pub(crate) title: &'static str,
    /// Where the career stands, then who it is with and how far it is once the saved careers list it.
    pub(crate) lines: Vec<String>,
    /// What the player does in F1 25 once it is up. Empty from then on, when the session's wait says it.
    pub(crate) steps: Vec<JoinStep>,
    /// What to do if the game doesn't get there by itself, under the steps.
    pub(crate) note: Option<&'static str>,
    /// The addons the career uses, as "name version": its set, the same for every player. Empty for a career
    /// without a set, or before the room has its terms.
    pub(crate) addons: Vec<String>,
}

impl CareerCard {
    /// `None` outside a career room and once the room is over. `now` is in Unix seconds.
    pub(crate) fn of(state: &SessionState, careers: &Careers, now: u64) -> Option<Self> {
        let room = state
            .room
            .as_ref()
            .filter(|r| r.is_career() && !state.phase.is_over())?;
        let career = CareerNow::of(room.career_id.as_deref(), careers.began_new);
        let saved = career.id().and_then(|id| careers.find(id)).map(|listed| {
            // The room that has it open is this one.
            let here = Career {
                room: None,
                ..listed.clone()
            };
            let title = career_title(&here);
            match career_meta(&here, now) {
                meta if meta.is_empty() => title,
                meta => format!("{title} \u{00b7} {meta}"),
            }
        });
        let lines = career.detail(saved.is_some()).into_iter().chain(saved).collect();
        let ahead = game_ahead(state);
        Some(Self {
            title: career.title(),
            lines,
            steps: if ahead {
                career_steps(state.host, &career)
            } else {
                Vec::new()
            },
            note: ahead.then(career_by_hand),
            addons: career_addons(state),
        })
    }
}

/// The addons a career room's career uses, as "name version", without the launcher's own.
pub(crate) fn career_addons(state: &SessionState) -> Vec<String> {
    let Some(set) = state.career.as_ref().and_then(|t| t.profile.as_ref()) else {
        return Vec::new();
    };
    set.addons
        .iter()
        .filter(|a| !a.builtin)
        .map(|a| format!("{} {}", a.name, a.version))
        .collect()
}
