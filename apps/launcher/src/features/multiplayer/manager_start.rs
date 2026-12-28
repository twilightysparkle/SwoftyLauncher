//! What F1 Manager 2024's room page says from Play until the player's game is in the room: one calm line while it
//! starts, and a warning with what to do only when something is really wrong. The technical reasons go to the log.

use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::games::f1_manager_24::conflicts::ue4ss;
use swofty_core::games::f1_manager_24::multiplayer::{Fault, LivePage, Notice, Room, Seat, refused_players};
use swofty_i18n::{tr, trf};

use super::manager::sentence;
use super::manager_born::making_text;
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::ui::Callout;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;

/// How long the running game may take into the room before the page says that it takes long. In 240 starts from logs the
/// game's core answered after 101 s at the latest, 11 s at the median, and its main menu was up after 128 s.
const SLOW: Duration = Duration::from_secs(240);
/// How long the running game may look for what the room needs in it before a lack counts: the core looks again for what it
/// doesn't find at first.
const SETTLES: Duration = Duration::from_secs(20);
/// How long a game that was in the room may be out of it before the page says so: the module starts its session again
/// when a player joins, which takes a moment.
const BLINK: Duration = Duration::from_secs(5);
/// How long the page says that the game starts again for the room it made while no start of it is under way.
const AGAIN: Duration = Duration::from_secs(30);

/// How long Play waits for the launcher of a player who just joined. The launcher sends its check within seconds of
/// joining; the room starts without it after that.
pub(super) const LAUNCHER_WAIT: Duration = Duration::from_secs(15);

/// Why the room's game wasn't started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotStarted {
    pub(crate) why: String,
    /// Nothing failed: it only has to wait for another player.
    pub(crate) waits: bool,
}

impl From<String> for NotStarted {
    fn from(why: String) -> Self {
        Self { why, waits: false }
    }
}

/// Where the player's own game is on its way into the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Starting,
    /// It made the room's career, and the launcher closes it and starts it again for the room.
    Again,
    /// It was in the room and gets back into it.
    Returning,
    Slow,
    /// It closed before it was in the room.
    Closed,
}

/// What the log hears of a start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Told {
    /// Why the game isn't in the room yet, in the module's words.
    Waits(String),
    /// The game came into the room this many seconds after Play.
    In(u64),
    /// It runs for this many seconds without being in the room.
    Slow(u64),
    Closed,
}

impl fmt::Display for Told {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Told::Waits(why) => write!(f, "the game isn't in the room yet: {why}"),
            Told::In(secs) => write!(f, "the game is in the room after {secs} s"),
            Told::Slow(secs) => write!(f, "the game runs and isn't in the room after {secs} s"),
            Told::Closed => write!(f, "the game closed before it was in the room"),
        }
    }
}

/// The launcher's view of the room's game: whether Play is starting it, and whether it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct On {
    pub(super) starting: bool,
    pub(super) playing: bool,
    /// The launcher closes the game to start it again for the room it made.
    pub(super) again: bool,
}

/// The way of the room's game from Play into the room, looked at each second.
#[derive(Debug, Default)]
pub(crate) struct Start {
    /// Since when the game is on its way into the room.
    since: Option<Instant>,
    /// Since when it runs without being in the room: Steam may take minutes before the game runs, and says so itself.
    running: Option<Instant>,
    /// It ran since this Play.
    ran: bool,
    /// It was in the room since this Play.
    joined: bool,
    /// Since when the launcher starts it again for the room it made.
    again: Option<Instant>,
    way: Option<Way>,
    /// It runs for [`SETTLES`], so what it lacks counts.
    settled: bool,
    /// The technical reasons this start's log has already.
    logged: Vec<String>,
}

impl Start {
    /// A made-up way, for the page's previews.
    pub(super) fn preview(way: Way) -> Self {
        Self {
            way: Some(way),
            settled: true,
            ..Self::default()
        }
    }

    pub(super) fn way(&self) -> Option<Way> {
        self.way
    }

    /// Whether a lack of the game may still pass, because it has only begun to run.
    pub(super) fn unsettled(&self) -> bool {
        matches!(self.way, Some(Way::Starting | Way::Again | Way::Returning)) && !self.settled
    }

    /// The game the launcher closed at `at`, to start it again for the room it made, is gone.
    pub(super) fn starts_again(&mut self, at: Instant) {
        *self = Self {
            again: Some(at),
            ..Self::default()
        };
    }

    /// Takes in how things are at `at` and gives the lines for the log. `page` is the live document, none until the
    /// module has one.
    pub(super) fn look(&mut self, at: Instant, in_room: bool, on: On, page: Option<&LivePage>) -> Vec<Told> {
        if !in_room {
            *self = Self::default();
            return Vec::new();
        }
        if on.again {
            self.again = Some(at);
        }
        if !on.starting && !on.playing {
            let lost = self.ran && !self.joined;
            // A start that was under way and is over didn't start the game.
            let again = self
                .again
                .filter(|t| self.since.is_none() && at.duration_since(*t) < AGAIN);
            let way = match (lost, again) {
                (true, _) => Some(Way::Closed),
                (false, Some(_)) => Some(Way::Again),
                (false, None) => self.way.filter(|w| *w == Way::Closed),
            };
            *self = Self {
                way,
                again,
                ..Self::default()
            };
            return match lost {
                true => vec![Told::Closed],
                false => Vec::new(),
            };
        }
        self.ran |= on.playing;
        let mut lines = Vec::new();
        if on.playing && page.is_some_and(|p| !p.starting()) {
            if let Some(since) = self.since.take() {
                lines.push(Told::In(at.duration_since(since).as_secs()));
            }
            self.running = None;
            self.settled = true;
            self.joined = true;
            self.again = None;
            self.way = None;
            return lines;
        }
        if let Some(why) = page.and_then(LivePage::why)
            && !self.logged.iter().any(|l| l == why)
        {
            self.logged.push(why.to_owned());
            lines.push(Told::Waits(why.to_owned()));
        }
        self.since.get_or_insert(at);
        if on.playing {
            self.running.get_or_insert(at);
        }
        let gone = self.running.map(|t| at.duration_since(t)).unwrap_or_default();
        self.settled = gone >= SETTLES;
        let way = match (gone >= SLOW, self.joined) {
            (true, _) => Some(Way::Slow),
            (false, false) if self.again.is_some() => Some(Way::Again),
            (false, false) => Some(Way::Starting),
            (false, true) => (gone >= BLINK).then_some(Way::Returning),
        };
        if way == Some(Way::Slow) && self.way != way {
            lines.push(Told::Slow(gone.as_secs()));
        }
        self.way = way;
        lines
    }
}

/// One line of the room page: calm with the loading sign, plain news, or a warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Line {
    Loading(String),
    News(String),
    Warning(String),
}

impl Line {
    fn draw(self, p: Palette) -> AnyElement {
        match self {
            Line::Loading(text) => h_flex()
                .gap(px(8.))
                .items_center()
                .child(Spinner::new().with_size(px(14.)).color(p.text_muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(font_px(13.))
                        .line_height(line_px(18.))
                        .text_color(p.text_muted)
                        .child(text),
                )
                .into_any_element(),
            Line::News(text) => Callout::info(text).into_any_element(),
            Line::Warning(text) => Callout::warning(text).into_any_element(),
        }
    }
}

/// The line while the game makes the career of a new room.
pub(super) fn making_career(one_start: bool, p: Palette) -> AnyElement {
    Line::Loading(making_text(one_start).to_owned()).draw(p)
}

/// What the player does about their own game when the room can't play with it.
pub(super) fn own_fault_text(fault: &Fault) -> String {
    match fault {
        Fault::Version => tr("Your version of F1 Manager 2024 can't play in rooms yet. Update the game and this launcher, then press Play again.").to_owned(),
        Fault::Tracks => tr("Your game has other track addons than the room. Close it, then press Play here to start it with the room's addons.").to_owned(),
        Fault::Core => tr("Your game is missing something rooms need. Close it, restart the launcher and press Play again.").to_owned(),
        Fault::Other(why) => format!("{} {}", sentence(why), tr("Close the game, then press Play here.")),
    }
}

/// `text` with the line about the player's own game missing something naming the file, when UE4SS is loaded into the
/// copy at `game`.
pub(super) fn name_ue4ss(text: String, game: Option<&Path>) -> String {
    let plain = own_fault_text(&Fault::Core);
    if !text.contains(&plain) {
        return text;
    }
    let Some(file) = game.and_then(ue4ss).and_then(|u| u.loader) else {
        return text;
    };
    let named = trf!(
        "Your game is missing something rooms need, and UE4SS in your F1 Manager 2024 folder may be why. Close the game, move {file} out of {folder} while you play in rooms (put it back afterwards), then press Play again.",
        file = file,
        folder = r"F1Manager24\Binaries\Win64"
    );
    text.replace(&plain, &named)
}

/// What `name` does about their game when the room can't play with it.
pub(super) fn fault_text(name: &str, fault: &Fault) -> String {
    match fault {
        Fault::Version => trf!(
            "{name}'s version of F1 Manager 2024 can't play in rooms yet. They need to update the game and their launcher.",
            name = name
        ),
        Fault::Tracks => trf!(
            "{name}'s game has other track addons than the room. They need to close it and press Play in the launcher.",
            name = name
        ),
        Fault::Core => trf!(
            "{name}'s game is missing something rooms need. They need to close it, restart the launcher and press Play again.",
            name = name
        ),
        Fault::Other(why) => trf!(
            "{name}'s game can't play in the room: {why}",
            name = name,
            why = sentence(why)
        ),
    }
}

fn way_line(way: Way) -> Line {
    match way {
        Way::Starting => Line::Loading(tr("Your game is starting. It joins the room by itself.").to_owned()),
        Way::Again => Line::Loading(
            tr("The new career is made. Your game closes and starts again by itself, once. Then you are in the room.")
                .to_owned(),
        ),
        Way::Returning => Line::Loading(tr("Your game is getting back into the room by itself.").to_owned()),
        Way::Slow => Line::Warning(
            tr("Your game is taking longer than usual to join the room. If it's already at its main menu, close it and press Play again.")
                .to_owned(),
        ),
        Way::Closed => Line::Warning(
            tr("Your game closed before it was in the room. Press Play to start it again.").to_owned(),
        ),
    }
}

/// The module's words while the host's career loads by itself. Any other text of that kind asks something of the player.
const LOADS_BY_ITSELF: [&str; 2] = [
    "this game is taking the host's career",
    "your game is loading the host's career",
];

fn waits_for_host(room: &Room) -> Line {
    Line::Loading(match room.members.iter().find(|m| m.host) {
        Some(host) => trf!("Waiting for {name}'s game to join the room.", name = host.name),
        None => tr("Waiting for the host's game to join the room.").to_owned(),
    })
}

/// What keeps a player's game, which is in the room, from playing along with the host's.
fn along_line(room: &Room, page: &LivePage) -> Option<Line> {
    let why = page.not_live.as_deref()?;
    Some(match page.not_live_kind.as_deref() {
        Some("starting") => return None,
        Some("joining") => match page
            .members
            .iter()
            .find(|m| m.host)
            .map(|m| (&m.name, m.is_starting()))
        {
            Some((name, true)) => Line::Loading(trf!("{name}'s game is starting.", name = name)),
            Some((name, false)) => {
                Line::Loading(trf!("Waiting for {name}'s game to join the room.", name = name))
            }
            None => waits_for_host(room),
        },
        Some("importing") if LOADS_BY_ITSELF.iter().any(|t| why.starts_with(t)) => {
            Line::Loading(tr("Your game is loading the host's career. It opens by itself.").to_owned())
        }
        Some("live_off" | "version" | "launcher" | "own_weekend") => Line::Warning(sentence(why)),
        _ => Line::News(sentence(why)),
    })
}

/// The one line about the player's own game.
pub(super) fn own_line(room: &Room, start: &Start, page: Option<&LivePage>) -> Option<Line> {
    let way = start.way();
    if let Some(fault) = page.and_then(LivePage::own_fault).filter(|_| !start.unsettled()) {
        return Some(Line::Warning(own_fault_text(&fault)));
    }
    // Starting this game again can't help while it is the host who is missing.
    if !room.host && way != Some(Way::Closed) && page.is_some_and(LivePage::waits_for_host) {
        return Some(waits_for_host(room));
    }
    way.map(way_line)
        .or_else(|| page.filter(|p| !p.starting()).and_then(|p| along_line(room, p)))
}

/// The lines about the other players' games: who is still starting, and whose game the room can't play with. The one the
/// room is paused for has its own line, and a guest's own line names the host.
pub(super) fn other_lines(page: &LivePage) -> Vec<Line> {
    let mut lines: Vec<Line> = page
        .faults()
        .into_iter()
        .filter(|(m, _)| page.paused.as_ref().is_none_or(|p| p.member != m.id))
        .map(|(m, fault)| Line::Warning(fault_text(&m.name, &fault)))
        .collect();
    let named = |id: &str| {
        page.not_live_kind.as_deref() == Some("joining") && page.member(id).is_some_and(|m| m.host)
    };
    lines.extend(
        page.members
            .iter()
            .filter(|m| m.id != page.me && !m.watches() && m.connected && m.is_starting())
            .filter(|m| m.fault().is_none() && !named(&m.id))
            .map(|m| Line::Loading(trf!("{name}'s game is starting.", name = m.name))),
    );
    lines.extend(
        page.members
            .iter()
            .filter(|m| page.seat(m) == Seat::Silent)
            .map(|m| {
                Line::Loading(trf!(
                    "{name}'s launcher hasn't answered yet. {name} can still join.",
                    name = m.name
                ))
            }),
    );
    lines
}

/// Waits until `silent` names no player any more, or until `again` says that the time is up; `again` also takes the time
/// between two looks. `say` hears what the player reads while it waits, and none after. Gives the players still not
/// heard from.
pub(super) fn wait_for_launchers(
    mut silent: impl FnMut() -> Vec<String>,
    mut again: impl FnMut() -> bool,
    mut say: impl FnMut(Option<String>),
) -> Vec<String> {
    let mut names = silent();
    while !names.is_empty() {
        say(Some(match names.as_slice() {
            [name] => trf!("Waiting for {name}'s launcher…", name = name),
            _ => trf!(
                "Waiting for these players' launchers: {names}…",
                names = names.join(", ")
            ),
        }));
        if !again() {
            break;
        }
        names = silent();
    }
    say(None);
    names
}

/// The room's start that the module refused with `why`, as the player `me` reads it.
pub(super) fn refused_start(why: &str, me: &str) -> NotStarted {
    let players = refused_players(why);
    NotStarted {
        why: start_refusal(why, me),
        waits: !players.is_empty() && players.iter().all(|(_, fault)| fault.is_none()),
    }
}

/// Why the room's start was refused, as the player `me` reads it; `why` is the module's reason.
fn start_refusal(why: &str, me: &str) -> String {
    let players = refused_players(why);
    let mut lines: Vec<String> = players
        .iter()
        .filter_map(|(name, fault)| {
            let fault = fault.as_ref()?;
            Some(match name == me {
                true => own_fault_text(fault),
                false => fault_text(name, fault),
            })
        })
        .collect();
    let silent: Vec<&str> = players
        .iter()
        .filter(|(_, fault)| fault.is_none())
        .map(|(name, _)| name.as_str())
        .collect();
    match silent.as_slice() {
        [] => {}
        [name] => lines.push(trf!(
            "The room can't start yet, because {name}'s launcher hasn't answered. Press Play again in a moment.",
            name = name
        )),
        _ => lines.push(trf!(
            "The room can't start yet, because these players' launchers haven't answered: {names}. Press Play again in a moment.",
            names = silent.join(", ")
        )),
    }
    if !lines.is_empty() {
        return lines.join(" ");
    }
    match why.contains("grant was refused") {
        true => tr("The room couldn't start. Press Play again. If that doesn't help, restart the launcher.")
            .to_owned(),
        false => sentence(why),
    }
}

/// The notices the room's log shows, newest first: a starting game's own reason isn't one of them.
pub(super) fn log_notices(page: &LivePage) -> Vec<Notice> {
    page.notices
        .iter()
        .rev()
        .filter(|n| !(page.starting() && n.kind == "stuck"))
        .take(8)
        .cloned()
        .collect()
}

impl Shell {
    /// Follows the room's game from Play into the room. Runs each second.
    pub(super) fn manager_start_tick(&mut self, cx: &mut Context<Self>) {
        let on = On {
            starting: self
                .games
                .side_of(swofty_core::game::GameId::F1Manager24)
                .is_some_and(|s| s.starting),
            playing: self.manager.playing,
            again: self.manager.relaunch.is_some(),
        };
        let m = &mut self.manager;
        let before = m.start.way();
        for line in m
            .start
            .look(Instant::now(), m.view.room.is_some(), on, m.view.live.as_ref())
        {
            note(&format!("play: F1 Manager 2024: multiplayer: {line}"));
        }
        if on.starting || m.start.way() != before {
            cx.notify();
        }
    }

    /// The line about the player's own game, for the room's card.
    pub(super) fn manager_own_line(
        &self,
        room: &Room,
        page: Option<&LivePage>,
        p: Palette,
    ) -> Option<AnyElement> {
        // The room is in another launcher of the player's, and this one's last news of it is old.
        if self.manager.view.other.is_some() {
            return None;
        }
        let waits = self
            .games
            .side_of(swofty_core::game::GameId::F1Manager24)
            .and_then(|s| s.launchers_waited());
        let line = match waits {
            Some(text) => Line::Loading(text),
            None => own_line(room, &self.manager.start, page)?,
        };
        let line = match line {
            Line::Warning(text) => Line::Warning(name_ue4ss(text, self.manager_copy().as_deref())),
            other => other,
        };
        let calm = matches!(line, Line::Loading(_));
        Some(
            div()
                .when(calm, |d| d.px(px(18.)).pb(px(16.)))
                .child(line.draw(p))
                .into_any_element(),
        )
    }

    /// The lines about the other players' games, outside race sessions.
    pub(super) fn manager_other_lines(&self, page: Option<&LivePage>, p: Palette) -> Option<AnyElement> {
        if self.manager.view.other.is_some() {
            return None;
        }
        let lines = other_lines(page.filter(|g| g.race.is_none())?);
        (!lines.is_empty()).then(|| {
            v_flex()
                .gap(px(10.))
                .children(lines.into_iter().map(|line| line.draw(p)))
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use core::prelude::v1::test;

    const HELD: &str = "this computer's game is not held yet; connection timed out";

    fn room() -> Room {
        serde_json::from_value(json!({
            "code": "F1-ABC123", "user": "u-ari",
            "members": [{"user": "u-bo", "name": "Bo", "host": true}, {"user": "u-ari", "name": "Ari"}],
        }))
        .unwrap()
    }

    /// The live document as the module sends it, with `over` in place of its own fields.
    fn page(over: Value) -> LivePage {
        let mut doc = json!({
            "phase": 2, "me": "u-ari",
            "members": [
                {"id": "u-bo", "name": "Bo", "host": true, "connected": true},
                {"id": "u-ari", "name": "Ari", "connected": true},
            ],
        });
        for (key, value) in over.as_object().unwrap() {
            doc[key] = value.clone();
        }
        serde_json::from_value(doc).unwrap()
    }

    fn starting(why: &str) -> LivePage {
        let blocked = [
            "the room can't start live yet (",
            why,
            ") and this game's Continue is not held",
        ]
        .concat();
        page(json!({
            "not_live": why, "not_live_kind": "starting", "blocked": blocked, "blocked_kind": "starting",
            "members": [
                {"id": "u-bo", "name": "Bo", "host": true, "connected": true},
                {"id": "u-ari", "name": "Ari", "connected": true, "blocked": blocked, "blocked_kind": "starting"},
            ],
        }))
    }

    const PLAY: On = On {
        starting: true,
        playing: false,
        again: false,
    };
    const RUNS: On = On {
        starting: false,
        playing: true,
        again: false,
    };
    const OFF: On = On {
        starting: false,
        playing: false,
        again: false,
    };

    fn after(from: Instant, secs: u64) -> Instant {
        from + Duration::from_secs(secs)
    }

    #[test]
    fn a_normal_start_shows_one_calm_line_until_the_game_is_in_the_room() {
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, OFF, None);
        assert_eq!(start.way(), None, "nothing before Play");
        start.look(after(t, 1), true, PLAY, None);
        assert_eq!(start.way(), Some(Way::Starting));
        let doc = starting(HELD);
        let lines = start.look(after(t, 20), true, RUNS, Some(&doc));
        assert_eq!(lines, vec![Told::Waits(HELD.into())]);
        assert!(
            start.look(after(t, 21), true, RUNS, Some(&doc)).is_empty(),
            "each reason is logged once"
        );
        let Some(Line::Loading(text)) = own_line(&room(), &start, Some(&doc)) else {
            panic!("a normal start isn't calm");
        };
        for word in ["held", "Continue", "live check", "timed out"] {
            assert!(!text.contains(word), "{text}");
        }
        assert_eq!(other_lines(&doc), vec![], "and nothing says it twice");
        let lines = start.look(after(t, 60), true, RUNS, Some(&page(json!({}))));
        assert_eq!(lines, vec![Told::In(59)]);
        assert_eq!(start.way(), None);
        assert_eq!(own_line(&room(), &Start::default(), Some(&page(json!({})))), None);
    }

    #[test]
    fn a_start_is_slow_only_past_the_slowest_one_seen() {
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, PLAY, None);
        start.look(after(t, 300), true, PLAY, None);
        assert_eq!(start.way(), Some(Way::Starting), "Steam takes its time");
        start.look(after(t, 301), true, RUNS, Some(&starting(HELD)));
        start.look(after(t, 430), true, RUNS, Some(&starting(HELD)));
        assert_eq!(start.way(), Some(Way::Starting));
        start.look(after(t, 541), true, RUNS, Some(&starting(HELD)));
        assert_eq!(start.way(), Some(Way::Slow));
        assert!(matches!(
            own_line(&room(), &start, Some(&starting(HELD))),
            Some(Line::Warning(_))
        ));
        start.look(after(t, 550), true, RUNS, Some(&page(json!({}))));
        assert_eq!(start.way(), None, "it came after all");
    }

    #[test]
    fn a_game_that_closes_on_its_way_is_told_until_the_next_play_and_one_that_was_in_the_room_is_not() {
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, RUNS, None);
        start.look(after(t, 5), true, OFF, None);
        assert_eq!(start.way(), Some(Way::Closed));
        start.look(after(t, 6), true, OFF, None);
        assert_eq!(start.way(), Some(Way::Closed));
        start.look(after(t, 7), true, PLAY, None);
        assert_eq!(start.way(), Some(Way::Starting));
        start.look(after(t, 8), true, OFF, None);
        assert_eq!(start.way(), None, "a refused start says why itself");
        start.look(after(t, 9), true, RUNS, Some(&page(json!({}))));
        start.look(after(t, 10), true, OFF, None);
        assert_eq!(start.way(), None);
        start.look(after(t, 13), true, RUNS, None);
        start.look(after(t, 14), false, RUNS, None);
        assert_eq!(start.way(), None, "out of the room");
    }

    #[test]
    fn a_new_rooms_page_says_that_the_game_starts_again_until_it_is_in_the_room() {
        let closing = On { again: true, ..RUNS };
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, closing, None);
        assert_eq!(start.way(), Some(Way::Again), "while the first game still closes");
        start.starts_again(after(t, 5));
        start.look(after(t, 6), true, OFF, None);
        assert_eq!(
            start.way(),
            Some(Way::Again),
            "the launcher closed it for the room it made"
        );
        start.look(after(t, 8), true, PLAY, None);
        start.look(after(t, 60), true, RUNS, Some(&starting(HELD)));
        assert_eq!(start.way(), Some(Way::Again));
        assert!(matches!(
            own_line(&room(), &start, Some(&starting(HELD))),
            Some(Line::Loading(_))
        ));
        start.look(after(t, 70), true, RUNS, Some(&page(json!({}))));
        assert_eq!(start.way(), None);
        start.look(after(t, 80), true, OFF, None);
        start.look(after(t, 90), true, PLAY, None);
        assert_eq!(start.way(), Some(Way::Starting), "the next Play is a plain start");
    }

    #[test]
    fn a_second_start_that_fails_or_never_comes_is_not_promised_any_longer() {
        let t = Instant::now();
        let again = || {
            let mut start = Start::default();
            start.starts_again(t);
            start
        };
        let mut start = again();
        start.look(after(t, 1), true, PLAY, None);
        start.look(after(t, 2), true, OFF, None);
        assert_eq!(start.way(), None, "a refused start says why itself");
        let mut start = again();
        start.look(after(t, 29), true, OFF, None);
        assert_eq!(start.way(), Some(Way::Again));
        start.look(after(t, 30), true, OFF, None);
        assert_eq!(start.way(), None);
        let mut start = again();
        start.look(after(t, 1), true, RUNS, None);
        start.look(after(t, 2), true, OFF, None);
        assert_eq!(start.way(), Some(Way::Closed));
        start.look(after(t, 3), true, PLAY, None);
        assert_eq!(start.way(), Some(Way::Starting));
    }

    #[test]
    fn a_game_that_was_in_the_room_gets_back_quietly() {
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, RUNS, Some(&page(json!({}))));
        start.look(
            after(t, 1),
            true,
            RUNS,
            Some(&starting("the room has no key yet")),
        );
        assert_eq!(start.way(), None, "a moment while a player joins");
        start.look(
            after(t, 7),
            true,
            RUNS,
            Some(&starting("the room has no key yet")),
        );
        assert_eq!(start.way(), Some(Way::Returning));
        start.look(after(t, 8), true, RUNS, Some(&page(json!({}))));
        assert_eq!(start.way(), None);
    }

    #[test]
    fn a_game_the_room_can_not_play_with_is_warned_of_at_once_in_plain_words() {
        let doc =
            starting("this computer's game is not held yet; career.flow is unavailable: a hook is missing");
        let Some(Line::Warning(text)) = own_line(&room(), &Start::preview(Way::Starting), Some(&doc)) else {
            panic!("no warning");
        };
        assert!(!text.contains("career.flow"), "{text}");
        let doc = page(json!({"members": [
            {"id": "u-ari", "name": "Ari", "connected": true},
            {"id": "u-bo", "name": "Bo", "connected": true, "live": {"missing": ["race.control"]}},
            {"id": "u-cy", "name": "Cy", "connected": true, "starting": true},
            {"id": "u-di", "name": "Di", "connected": true, "live": {"missing": []}},
        ]}));
        assert_eq!(
            other_lines(&doc),
            vec![
                Line::Warning(fault_text("Bo", &Fault::Core)),
                Line::Loading("Cy's game is starting.".into()),
            ]
        );
    }

    #[test]
    fn a_guest_in_the_room_reads_what_it_waits_for_without_the_technical_frame() {
        let line = |kind: &str, why: &str| {
            own_line(
                &room(),
                &Start::default(),
                Some(&page(json!({"not_live": why, "not_live_kind": kind}))),
            )
            .unwrap()
        };
        assert_eq!(
            line(
                "joining",
                "the host's game hasn't started the room's live session yet"
            ),
            Line::Loading("Waiting for Bo's game to join the room.".into())
        );
        assert_eq!(
            line("importing", "this game is taking the host's career"),
            Line::Loading("Your game is loading the host's career. It opens by itself.".into())
        );
        assert_eq!(
            line("importing", "open the room's save in your game"),
            Line::News("Open the room's save in your game.".into())
        );
        assert_eq!(
            line("live_off", "live sessions are off in your game"),
            Line::Warning("Live sessions are off in your game.".into())
        );
        assert_eq!(
            line("behind", "the host is in Qualifying"),
            Line::News("The host is in Qualifying.".into())
        );
    }

    #[test]
    fn the_rooms_log_leaves_out_why_a_starting_game_is_not_in_the_room() {
        let mut doc = starting("the room has no key yet");
        let notice = |kind: &str, text: &str| Notice {
            kind: kind.into(),
            text: text.into(),
            ..Notice::default()
        };
        doc.notices = vec![
            notice("host", "Bo joined"),
            notice("stuck", "Stuck the room's live session: the room has no key yet"),
        ];
        assert_eq!(log_notices(&doc), vec![notice("host", "Bo joined")]);
        doc.not_live_kind = None;
        doc.blocked = None;
        assert_eq!(log_notices(&doc).len(), 2);
    }

    #[test]
    fn a_game_missing_something_names_the_ue4ss_file_when_ue4ss_is_in_it() {
        let game = std::env::temp_dir().join(format!("swofty-room-ue4ss-{}", std::process::id()));
        let exe_dir = swofty_core::games::f1_manager_24::native::win64_dir(&game);
        std::fs::create_dir_all(exe_dir.join("ue4ss/Mods")).unwrap();
        let plain = own_fault_text(&Fault::Core);
        assert_eq!(name_ue4ss(plain.clone(), Some(&game)), plain, "nothing loads it");

        std::fs::write(exe_dir.join("dwmapi.dll"), b"MZ").unwrap();
        let text = name_ue4ss(plain.clone(), Some(&game));
        assert!(
            text.contains("UE4SS") && text.contains("move dwmapi.dll out of"),
            "{text}"
        );
        assert!(text.contains("put it back"), "{text}");
        assert_eq!(name_ue4ss("Another line.".into(), Some(&game)), "Another line.");
        assert_eq!(name_ue4ss(plain.clone(), None), plain);
        std::fs::remove_dir_all(&game).ok();
    }

    #[test]
    fn a_refused_start_says_who_is_silent_and_whose_game_can_not_play() {
        let why = "the room can't start live until every game is ready: Ari: race.control (unavailable: no hook); Bo: no live report yet; Cy: race.read (missing)";
        let text = start_refusal(why, "Ari");
        assert!(text.starts_with(&own_fault_text(&Fault::Core)), "{text}");
        assert!(text.contains(&fault_text("Cy", &Fault::Core)), "{text}");
        assert!(
            text.contains("because Bo's launcher hasn't answered."),
            "only the silent one is unknown: {text}"
        );
        assert!(!text.contains("race."), "{text}");
        assert!(!start_refusal("the session's grant was refused: no such copy", "Ari").contains("grant"));
        assert_eq!(start_refusal("the room is closed", "Ari"), "The room is closed.");
        assert!(!refused_start(why, "Ari").waits, "Cy's game really can't play");
        assert!(!refused_start("the room is closed", "Ari").waits);
    }

    #[test]
    fn a_start_refused_only_for_silent_launchers_is_a_wait_and_blames_no_old_launcher() {
        let one = refused_start(
            "the room can't start live until every game is ready: Bo: no live report yet",
            "Ari",
        );
        assert!(one.waits, "{one:?}");
        assert!(one.why.contains("Bo's launcher hasn't answered"), "{one:?}");
        let two = refused_start(
            "the room can't start live until every game is ready: Bo: no live report yet; Cy: no live report yet",
            "Ari",
        );
        assert!(two.waits && two.why.contains("Bo, Cy"), "{two:?}");
        for text in [one.why, two.why] {
            assert!(!text.contains("update"), "{text}");
        }
    }

    /// Runs the wait over what each look finds, with time for `looks` of them. Gives who is left and what was said.
    fn waited(found: &[&[&str]], looks: usize) -> (Vec<String>, Vec<String>, usize) {
        let mut said = Vec::new();
        let (mut asked, mut slept) = (0, 0);
        let left = wait_for_launchers(
            || {
                let names = found[asked.min(found.len() - 1)];
                asked += 1;
                names.iter().map(|n| (*n).to_owned()).collect()
            },
            || {
                slept += 1;
                slept < looks
            },
            |text| said.push(text.unwrap_or_default()),
        );
        (left, said, slept)
    }

    #[test]
    fn play_goes_on_the_moment_the_launcher_of_a_new_player_answers() {
        assert_eq!(
            waited(&[&[]], 15),
            (vec![], vec![String::new()], 0),
            "no wait at all"
        );
        let (left, said, slept) = waited(&[&["Bo"], &["Bo"], &[]], 15);
        assert_eq!((left, slept), (vec![], 2));
        assert_eq!(
            said,
            ["Waiting for Bo's launcher…", "Waiting for Bo's launcher…", ""]
        );
    }

    #[test]
    fn play_stops_waiting_for_a_launcher_that_never_answers() {
        let (left, said, slept) = waited(&[&["Bo", "Cy"], &["Cy"]], 15);
        assert_eq!((left, slept), (vec!["Cy".to_owned()], 15));
        assert_eq!(said[0], "Waiting for these players' launchers: Bo, Cy…");
        assert_eq!(said[14..], ["Waiting for Cy's launcher…", ""]);
    }

    #[test]
    fn a_player_not_heard_from_when_the_room_runs_is_shown_calmly() {
        let doc = page(json!({"members": [
            {"id": "u-ari", "name": "Ari", "connected": true},
            {"id": "u-bo", "name": "Bo", "connected": true, "live": null},
            {"id": "u-cy", "name": "Cy", "connected": true, "live": {"missing": []}},
        ]}));
        let lines = other_lines(&doc);
        let [Line::Loading(text)] = lines.as_slice() else {
            panic!("{lines:?}");
        };
        assert!(text.starts_with("Bo's launcher hasn't answered yet."), "{text}");
    }

    #[test]
    fn a_lack_right_after_the_games_start_waits_until_the_core_has_looked_again() {
        let doc = starting("this computer's game is not held yet; career.flow is unavailable: no match");
        let (t, mut start) = (Instant::now(), Start::default());
        start.look(t, true, RUNS, Some(&doc));
        assert!(matches!(
            own_line(&room(), &start, Some(&doc)),
            Some(Line::Loading(_))
        ));
        start.look(after(t, 21), true, RUNS, Some(&doc));
        assert!(matches!(
            own_line(&room(), &start, Some(&doc)),
            Some(Line::Warning(_))
        ));
    }

    #[test]
    fn a_guest_whose_host_is_gone_waits_for_the_host_however_long_it_takes() {
        for why in ["the host is not in the room", "the room's career has no host yet"] {
            for way in [Way::Starting, Way::Slow] {
                assert_eq!(
                    own_line(&room(), &Start::preview(way), Some(&starting(why))),
                    Some(Line::Loading("Waiting for Bo's game to join the room.".into()))
                );
            }
        }
    }
}
