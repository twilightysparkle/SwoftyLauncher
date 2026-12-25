//! The page of a player whose room is gone: that it closed, what stays, and the way into the host's new one.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::multiplayer::{Link, Room};
use swofty_i18n::tr;

use super::manager::{View, Work, sentence};
use super::manager_careers::stays_line;
use super::manager_page::{hint, room_name};
use crate::shell::Shell;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::tokens::space::GUTTER;
use crate::ui::{Callout, PageHeader};

/// What the page says of a room that is gone. The module doesn't say whether the host closed it or stayed away too long,
/// so this doesn't either. Only a player the room let go of, or whom the server refuses, reads the module's reason.
pub(super) fn closed_line(view: &View) -> String {
    match (view.link_code.as_deref(), &view.link) {
        (Some("kicked" | "left" | "refused"), Some(Link::Closed(why))) if !why.trim().is_empty() => {
            sentence(why)
        }
        _ => tr("This room is closed.").to_owned(),
    }
}

/// What the player keeps of the career.
pub(super) fn keeps_line(room: &Room) -> &'static str {
    match room.team {
        Some(_) => tr("Your team and your save are kept."),
        None => tr("Your save is kept."),
    }
}

impl Shell {
    /// Whether the page shows `room` only as gone. Its host opens it again from the room's own page.
    pub(super) fn manager_over(&self, room: &Room) -> bool {
        !room.host && self.manager_room_closed()
    }

    /// Takes away what was open for the room when it closed: a trade, and the friends to invite.
    pub(super) fn manager_closed_check(&mut self) {
        if !self.manager_room_closed() {
            return;
        }
        self.manager.trading.dialog = None;
        let code = self.manager.view.room.as_ref().map(|r| &r.code);
        if self.social.invites.open.as_ref() == code {
            self.social.invites.open = None;
        }
    }

    pub(super) fn manager_closed_header(&self, room: &Room, cx: &mut Context<Self>) -> PageHeader {
        let m = &self.manager;
        // Leaving takes the room's record away, which the career still needs once the running game closes.
        let back = Button::new("f1m-mp-closed-back")
            .outline()
            .label(tr("Back to Multiplayer Career"))
            .loading(m.working == Some(Work::Leave))
            .disabled(m.working.is_some() || self.manager_running())
            .on_click(cx.listener(|this, _, _, cx| this.manager_leave(cx)));
        let back = match stays_line(room) {
            Some(line) => back.tooltip(line),
            None => back,
        };
        PageHeader::new(room_name(&room.name)).actions(back)
    }

    pub(super) fn manager_closed_body(&self, room: &Room, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let notices = self.manager_copy_notices(cx);
        let m = &self.manager;
        let error = m.error.clone().filter(|_| m.dialog.is_none());
        let running = self.manager_running().then(|| {
            hint(
                tr("F1 Manager 2024 is still running. Save and close it before you play the new room."),
                p,
            )
        });
        let join = Button::new("f1m-mp-closed-join")
            .primary()
            .label(tr("Join new room"))
            .loading(m.working == Some(Work::Rejoin))
            .disabled(m.working.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.manager_open_rejoin(cx)));
        v_flex()
            .id("f1m-mp-closed")
            .size_full()
            .overflow_y_scroll()
            .px(px(GUTTER))
            .pt(px(4.))
            .pb(px(32.))
            .gap(px(20.))
            .children(notices)
            .children(error.map(Callout::error))
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(font_px(16.))
                            .line_height(line_px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(closed_line(&m.view)),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .line_height(line_px(22.))
                            .text_color(p.text_muted)
                            .child(keeps_line(room)),
                    ),
            )
            .child(h_flex().child(join))
            .children(running)
            .children(self.manager_replaced_callout())
            .children(self.manager_left_line(p, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use swofty_core::games::f1_manager_24::multiplayer::{Link, Room};

    use super::super::manager::View;
    use super::super::manager_other::Other;
    use super::{closed_line, keeps_line};

    fn view(link: Link, code: Option<&str>) -> View {
        View {
            room: Some(Room {
                code: "F1-ABC123".into(),
                team: Some(3),
                ..Room::default()
            }),
            link: Some(link),
            link_code: code.map(str::to_owned),
            ..View::default()
        }
    }

    #[test]
    fn a_closed_room_is_open_nowhere_and_keeps_its_career() {
        let v = view(Link::Closed("the room closed".into()), Some("closed"));
        assert!(v.closed());
        assert!(v.open_room().is_none());
        assert!(v.room.is_some());
    }

    #[test]
    fn a_room_whose_connection_is_lost_or_not_there_yet_stays_open() {
        for link in [
            Link::Live,
            Link::Connecting,
            Link::Down("the room's live connection dropped".into()),
        ] {
            let v = view(link, None);
            assert!(!v.closed());
            assert!(v.open_room().is_some());
        }
    }

    #[test]
    fn a_room_open_in_another_launcher_is_not_closed() {
        let mut v = view(
            Link::Closed("this account connected to the room from somewhere else".into()),
            Some("replaced"),
        );
        v.other = Some(Other::Pc);
        assert!(!v.closed());
        assert!(v.open_room().is_some());
    }

    #[test]
    fn a_closed_room_blames_nobody_and_a_removed_player_reads_why() {
        let closed = |why: &str, code| closed_line(&view(Link::Closed(why.into()), code));
        assert_eq!(closed("the room closed", Some("closed")), "This room is closed.");
        assert_eq!(
            closed("the host closed the room", None),
            "This room is closed.",
            "an older module"
        );
        assert_eq!(
            closed("the host removed you from the room", Some("kicked")),
            "The host removed you from the room."
        );
    }

    #[test]
    fn a_player_without_a_team_reads_only_that_the_save_is_kept() {
        let room = Room {
            team: Some(3),
            ..Room::default()
        };
        assert_eq!(keeps_line(&room), "Your team and your save are kept.");
        assert_eq!(keeps_line(&Room::default()), "Your save is kept.");
    }
}
