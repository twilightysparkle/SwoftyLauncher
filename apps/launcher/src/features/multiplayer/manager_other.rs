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

/// Where the room is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Other {
    /// Another launcher on this PC runs the room's game, and this one stays out.
    Playing,
    /// Another launcher on this PC took the room over.
    Window,
    /// No other launcher is open here.
    Pc,
}

impl Other {
    pub(super) fn line(self) -> &'static str {
        match self {
            Self::Playing | Self::Window => tr("Open in another launcher window"),
            Self::Pc => tr("Opened on another PC"),
        }
    }

    /// What the player can do about it. `running` is F1 Manager 2024 on this PC.
    fn way(self, running: bool) -> &'static str {
        match (self, running) {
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

    /// Why Play doesn't start the game here while this launcher stays out of the room.
    pub(super) fn no_play(self) -> &'static str {
        match self {
            Self::Playing => tr("Your room is open in another launcher window. Go on there."),
            Self::Window | Self::Pc => {
                tr("Your room is open in another launcher window. Go on there, or press Bring it here first.")
            }
        }
    }

    /// Whether the room can be brought here now. While its game runs, the room's connection belongs to that game's
    /// session and doesn't start again.
    fn can_bring(self, running: bool) -> bool {
        self != Self::Playing && !running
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
/// the connection `link` with its reason `code` says.
pub(super) fn other(
    held: Option<Other>,
    link: Option<&Link>,
    code: Option<&str>,
    look: impl FnOnce() -> Seen,
) -> Option<Other> {
    if held.is_some() {
        return held;
    }
    let replaced =
        code == Some(REPLACED) || matches!(link, Some(Link::Closed(why)) if why.contains(REPLACED_SAYS));
    replaced.then(|| match look() {
        Seen::Plays => Other::Playing,
        Seen::Open => Other::Window,
        Seen::None => Other::Pc,
    })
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
        Callout::warning(other.way(running)).actions(h_flex().children(bring))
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
            for here in [Other::Playing, Other::Window] {
                assert!(!here.way(running).contains("another PC") && !here.line().contains("PC"));
            }
            assert!(Other::Pc.way(running).contains("another PC"));
        }
    }

    #[test]
    fn the_room_is_brought_here_only_while_its_game_is_closed() {
        assert!(Other::Window.can_bring(false) && Other::Pc.can_bring(false));
        assert!(!Other::Window.can_bring(true) && !Other::Pc.can_bring(true));
        for other in [Other::Playing, Other::Window] {
            assert_eq!(other.no_play().contains("Bring it here"), other.can_bring(false));
        }
        assert!(!Other::Playing.can_bring(false) && !Other::Playing.can_bring(true));
    }
}
