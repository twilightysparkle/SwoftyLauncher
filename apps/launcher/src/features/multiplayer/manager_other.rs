//! The room open in another launcher of this account: a second window on this PC, or another PC. The room itself isn't
//! closed, so the page says where it is and brings it here with the same code instead of opening it again.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, Link, REPLACED, Room, attach};
use swofty_i18n::tr;

use super::manager::Work;
use crate::shell::Shell;
use crate::ui::Callout;
use crate::ui::scale::Hit;

/// What modules that don't name the reason say once the server gave the room to a newer connection of the account.
const REPLACED_SAYS: &str = "from somewhere else";
/// What such modules say while the server refuses this launcher's connection, as the room's game runs in another one.
const REFUSED_SAYS: &str = "This room is open on your other PC";

/// How old the server's word that the room's game runs elsewhere may be for Play to go by it. The module asks again
/// after 5 seconds at most and gives each try 10, and its word changes once the server doesn't answer.
const CURRENT_SECS: u64 = 20;

/// Where the room is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Other {
    /// Another launcher on this PC runs the room's game, and this one stays out.
    Playing,
    /// Another launcher on this PC took the room over.
    Window,
    /// Another launcher on this PC has the room, and the server keeps it there while its game runs.
    WindowPlays,
    /// No other launcher is open here.
    Pc,
    /// As `Pc`, and the server keeps the room there while its game runs.
    PcPlays,
}

impl Other {
    pub(super) fn line(self) -> &'static str {
        match self {
            Self::Playing | Self::Window | Self::WindowPlays => tr("Open in another launcher window"),
            Self::Pc | Self::PcPlays => tr("Opened on another PC"),
        }
    }

    /// What the player can do about it. `running` is F1 Manager 2024 on this PC. After bringing the room here `failed`,
    /// the page also offers to open or join it again below, as it may have closed.
    fn way(self, running: bool, failed: bool) -> &'static str {
        match (self, running) {
            (Self::Window, false) if failed => tr(
                "The room couldn't be brought here. If it is still open in the other window, go on there or try again. If it has closed, go on below.",
            ),
            (Self::Pc, false) if failed => tr(
                "The room couldn't be brought here. If it is still open on the other PC, go on there or try again. If it has closed, go on below.",
            ),
            (Self::WindowPlays, _) => tr(
                "Your room's game is running in another Swofty Launcher window on this PC. Go on there. Once the game has closed, the room comes here.",
            ),
            (Self::PcPlays, _) => tr(
                "Your room's game is running on another PC. Go on there. Once the game has closed, the room comes here.",
            ),
            (Self::Playing, _) => tr(
                "Your room and its game belong to another Swofty Launcher window on this PC. Go on there. To use this window instead, close that launcher: this one then takes over the room and the open game.",
            ),
            (Self::Window, true) => tr(
                "Your room was opened in another Swofty Launcher window on this PC. To go on here with your open game, close that window first. Then close this one and start Swofty Launcher again.",
            ),
            (Self::Pc, true) => tr(
                "Your room was opened on another PC. To go on here with your open game, close Swofty Launcher there first. Then close this one and start it again.",
            ),
            (Self::Window, false) => tr(
                "Your room was opened in another Swofty Launcher window on this PC. Go on there and close this one, or bring the room here. The code stays the same.",
            ),
            (Self::Pc, false) => tr(
                "Your room was opened on another PC. Go on there, or bring the room here. The code stays the same.",
            ),
        }
    }

    /// Where the room's game runs, while it runs in another launcher: the career can't be opened here then.
    pub(super) fn game_there(self) -> Option<&'static str> {
        match self {
            Self::Playing | Self::WindowPlays => Some(tr(
                "Your room's game is running in another Swofty Launcher window on this PC.",
            )),
            Self::PcPlays => Some(tr("Your room's game is running on another PC.")),
            Self::Window | Self::Pc => None,
        }
    }

    /// Why Play doesn't start the game here while this launcher stays out of the room. It names the button only where
    /// the page has it.
    pub(super) fn no_play(self, running: bool) -> &'static str {
        let here = matches!(self, Self::Playing | Self::Window | Self::WindowPlays);
        match (here, self.can_bring(running)) {
            (true, false) => tr("Your room is open in another launcher window. Go on there."),
            (true, true) => {
                tr("Your room is open in another launcher window. Go on there, or press Bring it here first.")
            }
            (false, false) => tr("Your room is open on another PC. Go on there."),
            (false, true) => {
                tr("Your room is open on another PC. Go on there, or press Bring it here first.")
            }
        }
    }

    /// Whether the room can be brought here now. While its game runs, here or there, the room's connection belongs to
    /// that game's session.
    fn can_bring(self, running: bool) -> bool {
        matches!(self, Self::Window | Self::Pc) && !running
    }
}

/// What another launcher on this PC does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    None,
    Open,
    /// It runs the room's game.
    Plays,
}

/// Where the room is open when this launcher doesn't have it: as `held` when it stays out, else as
/// the connection `link` with its reason `code` says. The server closes a connection that another launcher took over, and
/// refuses one while the room's game runs elsewhere; the module tries a refused one again.
pub(super) fn other(
    held: Option<Other>,
    link: Option<&Link>,
    code: Option<&str>,
    look: impl FnOnce() -> Seen,
) -> Option<Other> {
    if held.is_some() {
        return held;
    }
    let named = code == Some(REPLACED);
    let refused = matches!(link, Some(Link::Down(why)) if named || why.starts_with(REFUSED_SAYS));
    let replaced = refused || named || matches!(link, Some(Link::Closed(why)) if why.contains(REPLACED_SAYS));
    replaced.then(|| match (look(), refused) {
        (Seen::Plays, _) => Other::Playing,
        (Seen::Open, false) => Other::Window,
        (Seen::Open, true) => Other::WindowPlays,
        (Seen::None, false) => Other::Pc,
        (Seen::None, true) => Other::PcPlays,
    })
}

/// Why Play is refused at once: the server just said again that the room's game runs in another launcher. While it can't
/// be reached or its word is old, Play goes on and the server decides. A module that doesn't say how old its word is
/// (`age`) is taken at it.
pub(super) fn refuses_play(
    other: Option<Other>,
    link: Option<&Link>,
    age: Option<u64>,
) -> Option<&'static str> {
    let refused = matches!(link, Some(Link::Down(_))) && age.is_none_or(|secs| secs <= CURRENT_SECS);
    match other {
        Some(plays @ (Other::WindowPlays | Other::PcPlays)) if refused => Some(plays.way(false, false)),
        _ => None,
    }
}

/// Whether another launcher on this PC runs the game of `room` in the copy `copy`.
pub(super) fn plays(root: &Path, copy: Option<&Path>, room: Option<&Room>) -> bool {
    let (Some(copy), Some(room)) = (copy, room) else {
        return false;
    };
    matches!(
        attach::find(root, copy, room, swofty_core::catalog::now_secs()),
        attach::Left::Held
    )
}

/// Why this launcher doesn't connect to its room: another one `plays` the room's game, or this one `stayed_out` for
/// that and the other is still open, which may have days to send once the game has closed.
pub(super) fn keeps_out(
    plays: bool,
    stayed_out: bool,
    another_launcher: impl FnOnce() -> bool,
) -> Option<Other> {
    match (plays, stayed_out) {
        (true, _) => Some(Other::Playing),
        (false, true) => another_launcher().then_some(Other::Window),
        (false, false) => None,
    }
}

/// Looks for another launcher on this PC, `before` being what there was the last time. One seen here stays the one
/// that took the room, also once it has closed.
pub(super) fn look(root: &Path, copy: Option<&Path>, before: Option<Seen>) -> Seen {
    if !another_launcher() {
        return match before {
            Some(Seen::Open | Seen::Plays) => Seen::Open,
            _ => Seen::None,
        };
    }
    let room = mp::loaded().and_then(|c| c.room());
    match plays(root, copy, room.as_ref()) {
        true => Seen::Plays,
        false => Seen::Open,
    }
}

/// Whether another launcher is open on this PC.
pub(super) fn another_launcher() -> bool {
    let name = if cfg!(windows) {
        "swofty-launcher.exe"
    } else {
        "swofty-launcher"
    };
    let me = std::process::id();
    swofty_core::platform::process::running_named(name)
        .into_iter()
        .any(|pid| pid != me)
}

impl Shell {
    pub(super) fn manager_other_callout(&self, other: Other, room: &Room, cx: &mut Context<Self>) -> Callout {
        let m = &self.manager;
        let running = self.manager_running();
        let code = room.code.clone();
        let failed = m.not_back.as_ref() == Some(&code) && matches!(m.view.link, Some(Link::Closed(_)));
        let bring = other.can_bring(running).then(|| {
            Button::new("f1m-mp-bring-here")
                .primary()
                .tap_sm()
                .icon(IconName::LogIn)
                .label(tr("Bring it here"))
                .loading(m.working == Some(Work::BringHere))
                .disabled(m.working.is_some())
                .on_click(cx.listener(move |this, _, _, cx| this.manager_bring_here(code.clone(), cx)))
        });
        let callout = Callout::warning(other.way(running, failed));
        match bring {
            Some(bring) => callout.actions(h_flex().child(bring)),
            None => callout,
        }
    }

    /// Takes the room `code`, which this launcher is still in, back from the other launcher. Joining it again tells the
    /// module that the player wants it here, and the watcher starts anew because an older module keeps a connection
    /// that was taken over closed.
    fn manager_bring_here(&mut self, code: String, cx: &mut Context<Self>) {
        let asked = code.clone();
        self.manager_run(
            Work::BringHere,
            move |ask, client| {
                // The room's game may have started in the other launcher since the page last looked.
                if plays(&ask.root, ask.copy.as_deref(), client.room().as_ref()) {
                    return Ok(None);
                }
                ask.with(|here| {
                    let room = client.rejoin(&ask.token, here, &code)?;
                    client.live_stop();
                    client.live_start(&ask.token, here)?;
                    Ok(Some(room))
                })
            },
            move |this, got: Result<Option<Room>, String>, cx| {
                if matches!(got, Ok(None)) {
                    this.manager_stay_out(cx);
                }
                if matches!(got, Ok(Some(_))) {
                    this.manager.held = None;
                    this.manager.arm_failed = None;
                }
                this.manager.not_back = got.is_err().then_some(asked);
                this.manager.error = got.err();
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    const ALL: [Other; 5] = [
        Other::Playing,
        Other::Window,
        Other::WindowPlays,
        Other::Pc,
        Other::PcPlays,
    ];

    fn closed(why: &str) -> Link {
        Link::Closed(why.into())
    }

    #[test]
    fn a_room_taken_over_is_told_from_a_closed_one_with_and_without_a_reason_code() {
        let taken = closed("this account connected to the room from somewhere else");
        for (link, code) in [(&taken, None), (&closed("taken"), Some(REPLACED))] {
            assert_eq!(other(None, Some(link), code, || Seen::Open), Some(Other::Window));
            assert_eq!(other(None, Some(link), code, || Seen::None), Some(Other::Pc));
            let playing = other(None, Some(link), code, || Seen::Plays);
            assert_eq!(
                playing,
                Some(Other::Playing),
                "its game started after this launcher was in the room"
            );
            assert!(
                !playing.unwrap().can_bring(false),
                "that would end a running session"
            );
        }
        let never = || -> Seen { panic!("nothing to look for") };
        assert_eq!(other(None, Some(&closed("the room closed")), None, never), None);
        assert_eq!(other(None, Some(&Link::Live), None, never), None);
        assert_eq!(other(None, None, None, never), None);
        assert_eq!(
            other(Some(Other::Playing), None, None, never),
            Some(Other::Playing)
        );
    }

    #[test]
    fn a_launcher_that_stayed_out_waits_for_the_other_one_to_close() {
        let never = || -> bool { panic!("nothing to look for") };
        assert_eq!(keeps_out(true, false, never), Some(Other::Playing));
        assert_eq!(
            keeps_out(false, true, || true),
            Some(Other::Window),
            "its game closed"
        );
        assert_eq!(keeps_out(false, true, || false), None, "it closed too");
        assert_eq!(keeps_out(false, false, never), None, "a normal start");
    }

    #[test]
    fn the_same_pc_is_never_called_another_one() {
        for running in [true, false] {
            for here in [Other::Playing, Other::Window, Other::WindowPlays] {
                assert!(!here.way(running, false).contains("another PC") && !here.line().contains("PC"));
                assert!(here.no_play(running).contains("another launcher window"));
            }
            for there in [Other::Pc, Other::PcPlays] {
                assert!(there.way(running, false).contains("another PC") && there.line().contains("PC"));
                assert!(there.no_play(running).contains("another PC"));
            }
        }
        assert!(!Other::Window.way(false, true).contains("other PC"));
        assert!(Other::Pc.way(false, true).contains("other PC"));
    }

    #[test]
    fn the_room_is_brought_here_only_while_its_game_is_closed() {
        assert!(Other::Window.can_bring(false) && Other::Pc.can_bring(false));
        assert!(!Other::Window.can_bring(true) && !Other::Pc.can_bring(true));
        for other in [Other::Playing, Other::WindowPlays, Other::PcPlays] {
            assert!(!other.can_bring(false) && !other.can_bring(true));
        }
    }

    #[test]
    fn the_play_hint_names_the_button_only_where_the_page_has_it() {
        for other in ALL {
            for running in [true, false] {
                assert_eq!(
                    other.no_play(running).contains("Bring it here"),
                    other.can_bring(running),
                    "{other:?}, running: {running}"
                );
            }
        }
    }

    #[test]
    fn a_room_whose_game_runs_elsewhere_is_not_offered_here() {
        let gone = "This room is open on your other PC. If that PC has stopped, try again in two minutes.";
        for (why, code) in [
            ("This room is open on your other PC.", None),
            (gone, None),
            ("taken", Some(REPLACED)),
        ] {
            let refused = Link::Down(why.into());
            let seen = |look| other(None, Some(&refused), code, || look);
            assert_eq!(seen(Seen::None), Some(Other::PcPlays), "{why}");
            assert_eq!(seen(Seen::Open), Some(Other::WindowPlays), "{why}");
            assert_eq!(seen(Seen::Plays), Some(Other::Playing), "{why}");
        }
        let never = || -> Seen { panic!("nothing to look for") };
        let lost = Link::Down("timeout".into());
        assert_eq!(other(None, Some(&lost), Some("lost"), never), None);
        assert_eq!(other(None, Some(&lost), None, never), None);
    }

    #[test]
    fn a_room_whose_game_runs_elsewhere_says_so_in_the_words_of_the_box() {
        for other in ALL {
            let there = other.game_there();
            assert_eq!(there.is_none(), other.can_bring(false), "{other:?}");
            if let (Some(there), Other::WindowPlays | Other::PcPlays) = (there, other) {
                assert!(other.way(false, false).starts_with(there));
            }
        }
    }

    /// What the module tells the launcher, as its own test reads it from a room server that refuses, stops answering and
    /// gives the room away: a copy of `modules/f1m-mp/launcher/tests/fixtures/live-state.json` in the server's repository.
    const LIVE_STATE: &str = include_str!("fixtures/f1m-live-state.json");

    /// The module's message `name` as the launcher reads it. A module from before it named the reason sends the same
    /// without `link_code` and `link_age`.
    fn told(name: &str, names_reason: bool, age: u64) -> mp::Live {
        let all: serde_json::Value = serde_json::from_str(LIVE_STATE).unwrap();
        let mut said = all[name].clone();
        match names_reason {
            true => said["link_age"] = age.into(),
            false => drop(said.as_object_mut().unwrap().remove("link_code").unwrap()),
        }
        serde_json::from_value(said).unwrap()
    }

    fn seen(live: &mp::Live) -> Option<Other> {
        other(None, live.link.as_ref(), live.link_code.as_deref(), || Seen::None)
    }

    #[test]
    fn what_the_module_says_gives_the_box_and_stops_play() {
        for names_reason in [true, false] {
            for (name, wants) in [
                ("taken_over", Some(Other::Pc)),
                ("plays_there", Some(Other::PcPlays)),
                ("lets_go", Some(Other::PcPlays)),
                ("offline", None),
            ] {
                let live = told(name, names_reason, 3);
                assert_eq!(seen(&live), wants, "{name}, names the reason: {names_reason}");
                let stops = refuses_play(seen(&live), live.link.as_ref(), live.link_age);
                assert_eq!(stops.is_some(), wants == Some(Other::PcPlays), "{name}");
                let edits = super::super::live_room::can_edit(false, live.link.as_ref(), wants);
                assert_eq!(edits, name == "offline", "{name}");
            }
        }
        let old = told("plays_there", true, CURRENT_SECS + 1);
        assert_eq!(refuses_play(seen(&old), old.link.as_ref(), old.link_age), None);
    }

    /// Play with the link and the age of the server's word, as the launcher asks when it is pressed.
    fn play(link: &Link, age: Option<u64>) -> Option<&'static str> {
        refuses_play(other(None, Some(link), None, || Seen::None), Some(link), age)
    }

    #[test]
    fn play_is_refused_at_once_while_the_server_says_the_game_runs_elsewhere() {
        let refused = Link::Down("This room is open on your other PC.".into());
        for age in [0, CURRENT_SECS] {
            assert_eq!(play(&refused, Some(age)), Some(Other::PcPlays.way(false, false)));
        }
        let window = refuses_play(Some(Other::WindowPlays), Some(&refused), Some(0));
        assert_eq!(window, Some(Other::WindowPlays.way(false, false)));
    }

    #[test]
    fn play_leaves_it_to_the_server_when_the_launcher_is_offline_or_its_news_is_old() {
        assert_eq!(play(&Link::Down("timeout".into()), Some(0)), None, "offline");
        let refused = Link::Down("This room is open on your other PC.".into());
        assert_eq!(play(&refused, Some(CURRENT_SECS + 1)), None, "old");
    }

    #[test]
    fn play_is_allowed_again_once_the_other_game_has_closed() {
        assert_eq!(play(&Link::Live, Some(0)), None);
        let before = Some(Other::PcPlays);
        assert_eq!(
            refuses_play(before, Some(&Link::Live), Some(0)),
            None,
            "the page hasn't looked again yet"
        );
    }

    #[test]
    fn a_failed_try_says_what_the_box_below_it_is_for() {
        for other in ALL {
            let (first, again) = (other.way(false, false), other.way(false, true));
            assert_eq!(again.contains("go on below"), other.can_bring(false));
            assert_eq!(first == again, !other.can_bring(false));
            assert_eq!(
                other.way(true, true),
                other.way(true, false),
                "without the button"
            );
        }
    }

    #[test]
    fn the_room_page_shows_where_the_room_is_before_it_offers_to_open_it_again() {
        let page = include_str!("manager_page.rs");
        let room = page.split("fn manager_room(").nth(1).unwrap();
        let room: String = room
            .split("\n    fn ")
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        assert!(room.contains(".children(other).children(reopen)"));
    }
}
