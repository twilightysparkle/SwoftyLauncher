use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::Addon;
use swofty_core::game::GameId;
use swofty_core::social::{Invitation, Notification, NotificationKind, RoomRef};
use swofty_i18n::{tr, trf};

use crate::features::comments::known_game;
use crate::features::social::Social;
use crate::features::social::format::shared_career;
use crate::features::social::invite::invited_game;
use crate::shell::Shell;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;

/// Which notifications the panel lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum NoticeTab {
    #[default]
    All,
    Social,
    Launcher,
}

/// What a social notification row says: who, the sentence with their name in it, and a quote under it.
#[derive(Debug, PartialEq)]
pub(super) struct Words {
    pub actor: String,
    pub sentence: String,
    pub detail: Option<String>,
}

/// The buttons a social notification row offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Accept,
    Decline,
    Join,
    Play,
    DeclineInvite,
    Message,
    View,
}

impl Act {
    fn label(self) -> &'static str {
        match self {
            Self::Accept => tr("Accept"),
            Self::Decline | Self::DeclineInvite => tr("Decline"),
            Self::Join => tr("Join"),
            Self::Play => tr("Play"),
            Self::Message => tr("Message"),
            Self::View => tr("View"),
        }
    }

    fn primary(self) -> bool {
        matches!(
            self,
            Self::Accept | Self::Join | Self::Play | Self::Message | Self::View
        )
    }
}

pub(super) use swofty_core::time::now_secs;

/// Whether a room or game invite ran out at `now`.
pub(super) fn expired(n: &Notification, now: i64) -> bool {
    let runs_out = match n.kind {
        NotificationKind::RoomInvite | NotificationKind::GameInvite | NotificationKind::AddonInvite => true,
        kind => Invitation::of(kind).is_some() && answerable(n),
    };
    runs_out && n.data["expires_at"].as_i64().is_some_and(|at| at <= now)
}

/// The words of a social notification, or none for a kind this launcher doesn't know.
pub(super) fn words(n: &Notification) -> Option<Words> {
    let actor = n
        .actor
        .as_ref()
        .map(|a| {
            if a.name.is_empty() {
                a.handle.clone()
            } else {
                a.name.clone()
            }
        })
        .unwrap_or_default();
    let addon = n.data["addon_name"].as_str().unwrap_or_default().to_owned();
    let group = n.data["group_name"].as_str().unwrap_or_default().to_owned();
    let excerpt = n.data["excerpt"]
        .as_str()
        .filter(|e| !e.is_empty())
        .map(|e| format!("\u{201c}{e}\u{201d}"));
    let (sentence, detail) = match n.kind {
        NotificationKind::FriendRequest => (trf!("{name} sent you a friend request", name = actor), None),
        NotificationKind::FriendAccepted => (trf!("{name} accepted your friend request", name = actor), None),
        NotificationKind::RoomInvite => {
            let room = &n.data["room"];
            let shared = serde_json::from_value::<RoomRef>(room.clone()).is_ok_and(|r| r.shared_career());
            let sentence = match room["mode"].as_str() {
                _ if shared => trf!(
                    "{name} invited you to {kind}",
                    name = actor,
                    kind = shared_career()
                ),
                Some("coop") => trf!("{name} invited you to their Co-op career", name = actor),
                _ => trf!("{name} invited you to a race room", name = actor),
            };
            let seats = match (room["members"].as_u64(), room["seats"].as_u64()) {
                (Some(m), Some(s)) if s > 0 => {
                    Some(trf!("{members}/{seats} seats taken", members = m, seats = s))
                }
                _ => None,
            };
            (sentence, seats)
        }
        NotificationKind::CommentOnAddon => (
            trf!("{name} commented on {addon}", name = actor, addon = addon),
            excerpt,
        ),
        NotificationKind::CommentReply => (
            trf!(
                "{name} replied to your comment on {addon}",
                name = actor,
                addon = addon
            ),
            excerpt,
        ),
        NotificationKind::CommentPinned => (
            trf!(
                "{name} pinned your comment on {addon}",
                name = actor,
                addon = addon
            ),
            None,
        ),
        NotificationKind::System => {
            let title = n.data["title"].as_str().unwrap_or_default().to_owned();
            let body = n.data["body"]
                .as_str()
                .filter(|b| !b.is_empty())
                .map(str::to_owned);
            return Some(Words {
                actor: title.clone(),
                sentence: title,
                detail: body,
            });
        }
        NotificationKind::GameInvite => {
            let game = invited_game(n)?;
            (
                trf!(
                    "{name} asked you to play {game}",
                    name = actor,
                    game = game.info().name
                ),
                None,
            )
        }
        NotificationKind::AddonInvite => {
            let game = invited_game(n)?;
            (
                trf!(
                    "{name} invited you to {addon} in {game}",
                    name = actor,
                    addon = n.data["addon"]["name"].as_str().unwrap_or_default(),
                    game = game.info().name
                ),
                None,
            )
        }
        NotificationKind::CopublishInvite if !group.is_empty() => (
            trf!(
                "{name} invited {group} to publish {addon} with them",
                name = actor,
                group = group,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishInvite => (
            trf!(
                "{name} invited you to publish {addon} with them",
                name = actor,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishAccepted => (
            trf!(
                "{name} accepted your invitation to publish {addon}",
                name = actor,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishDeclined => (
            trf!(
                "{name} declined your invitation to publish {addon}",
                name = actor,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishRemoved if !group.is_empty() => (
            trf!(
                "{name} removed {group} as a publisher of {addon}",
                name = actor,
                group = group,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishRemoved => (
            trf!(
                "{name} removed you as a publisher of {addon}",
                name = actor,
                addon = addon
            ),
            None,
        ),
        NotificationKind::CopublishLeft => (
            trf!("{name} stopped publishing {addon}", name = actor, addon = addon),
            None,
        ),
        NotificationKind::GroupInvite => (
            trf!("{name} invited you to join {group}", name = actor, group = group),
            None,
        ),
        NotificationKind::GroupAccepted => (
            trf!(
                "{name} accepted your invitation to join {group}",
                name = actor,
                group = group
            ),
            None,
        ),
        NotificationKind::GroupDeclined => (
            trf!(
                "{name} declined your invitation to join {group}",
                name = actor,
                group = group
            ),
            None,
        ),
        NotificationKind::GroupRemoved => (
            trf!("{name} removed you from {group}", name = actor, group = group),
            None,
        ),
        NotificationKind::GroupLeft => (trf!("{name} left {group}", name = actor, group = group), None),
        NotificationKind::Other => return None,
    };
    Some(Words {
        actor,
        sentence,
        detail,
    })
}

/// The game a comment notification is about, when it isn't `shown`: the panel names it, as opening the comment
/// switches to it.
pub(super) fn other_game(n: &Notification, shown: GameId, catalogs: &[(GameId, &[Addon])]) -> Option<GameId> {
    known_game(n, catalogs.iter().copied()).filter(|g| *g != shown)
}

/// The buttons a social notification offers.
pub(super) fn acts(kind: NotificationKind) -> &'static [Act] {
    match kind {
        NotificationKind::FriendRequest
        | NotificationKind::CopublishInvite
        | NotificationKind::GroupInvite => &[Act::Accept, Act::Decline],
        NotificationKind::RoomInvite => &[Act::Join, Act::DeclineInvite],
        NotificationKind::GameInvite | NotificationKind::AddonInvite => &[Act::Play, Act::DeclineInvite],
        NotificationKind::FriendAccepted => &[Act::Message],
        NotificationKind::CommentOnAddon
        | NotificationKind::CommentReply
        | NotificationKind::CommentPinned
        | NotificationKind::CopublishAccepted
        | NotificationKind::CopublishDeclined
        | NotificationKind::CopublishRemoved
        | NotificationKind::CopublishLeft => &[Act::View],
        NotificationKind::System
        | NotificationKind::GroupAccepted
        | NotificationKind::GroupDeclined
        | NotificationKind::GroupRemoved
        | NotificationKind::GroupLeft
        | NotificationKind::Other => &[],
    }
}

/// Whether the publishing invitation `n` can still be answered: the server says it is open and no answer is on
/// its way from here.
pub(crate) fn answerable(n: &Notification) -> bool {
    n.data["open"].as_bool() == Some(true) && n.data["answer"].is_null()
}

/// The buttons `n` still offers: none on a publishing invitation that can't be answered.
pub(super) fn open_acts(n: &Notification) -> &'static [Act] {
    if Invitation::of(n.kind).is_some() && !answerable(n) {
        return &[];
    }
    acts(n.kind)
}

/// What became of an answered publishing invitation.
pub(super) fn answered(n: &Notification) -> Option<&'static str> {
    Invitation::of(n.kind)?;
    match n.data["answer"].as_str() {
        Some("pending") => Some(tr("Sending your answer…")),
        Some("accepted") => Some(tr("Accepted")),
        Some("declined") => Some(tr("Declined")),
        _ => (!answerable(n)).then(|| tr("Already answered or closed")),
    }
}

impl Shell {
    /// A social notification in the panel: avatar, who did what, when, an unread dot and its buttons.
    pub(super) fn social_notice_row(
        &self,
        n: &Notification,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let words = words(n)?;
        let gone = expired(n, now_secs());
        let elsewhere = other_game(n, self.games.active, &self.held_catalogs());
        let actor = n.actor.clone().unwrap_or_default();
        let face = crate::ui::face(None, &actor.id, &words.actor, 32., p);
        let bold = words
            .sentence
            .find(&words.actor)
            .filter(|_| !words.actor.is_empty())
            .map(|at| {
                (
                    at..at + words.actor.len(),
                    HighlightStyle {
                        color: Some(p.text),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..HighlightStyle::default()
                    },
                )
            });
        let sentence = StyledText::new(words.sentence.clone()).with_highlights(bold);
        let buttons: Vec<AnyElement> = open_acts(n)
            .iter()
            .map(|act| {
                let act = *act;
                let note = n.clone();
                let id = SharedString::from(format!("notice-{}-{act:?}", n.id));
                let button = Button::new(id).h(px(28.)).px(px(12.)).label(act.label());
                let button = if act.primary() {
                    button.primary()
                } else {
                    button.outline().border_color(p.border)
                };
                button
                    .disabled(
                        gone && matches!(
                            act,
                            Act::Join | Act::Play | Act::DeclineInvite | Act::Accept | Act::Decline
                        ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.notice_act(act, &note, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            h_flex()
                .id(SharedString::from(format!("social-notice-{}", n.id)))
                .flex_shrink_0()
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .items_start()
                .border_b_1()
                .border_color(p.border_variant)
                .when(!n.read, |d| d.bg(p.accent.opacity(0.06)))
                .child(face)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(font_px(13.))
                                .line_height(line_px(18.))
                                .text_color(p.text_muted)
                                .child(sentence),
                        )
                        .children(words.detail.map(|d| {
                            div()
                                .text_size(font_px(12.))
                                .line_height(line_px(17.))
                                .text_color(p.text_muted)
                                .line_clamp(2)
                                .child(d)
                        }))
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .text_size(font_px(11.))
                                .text_color(p.text_placeholder)
                                .child(crate::ui::format::ago_since(n.at as f64))
                                .when_some(elsewhere, |d, game| d.child("\u{b7}").child(game.info().name))
                                .when_some(answered(n), |d, answer| d.child("\u{b7}").child(answer))
                                .when(gone, |d| {
                                    d.child("\u{b7}")
                                        .child(div().text_color(p.warning).child(tr("Expired")))
                                }),
                        )
                        .when(!buttons.is_empty(), |d| {
                            d.child(h_flex().pt(px(6.)).gap(px(6.)).children(buttons))
                        }),
                )
                .child(
                    div().pt(px(6.)).size(px(8.)).flex_shrink_0().child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .when(!n.read, |d| d.bg(p.accent)),
                    ),
                )
                .into_any_element(),
        )
    }

    fn notice_act(&mut self, act: Act, n: &Notification, window: &mut Window, cx: &mut Context<Self>) {
        let request = n.data["request_id"].as_str().unwrap_or_default().to_owned();
        let invited = Invitation::of(n.kind).is_some();
        match act {
            Act::Accept | Act::Decline if invited => self.answer_invitation(n, act == Act::Accept, cx),
            Act::Accept => self.social.accept_request(&request, cx),
            Act::Decline => self.social.decline_request(&request, cx),
            Act::DeclineInvite => self.social.decline_invite(n, cx),
            Act::Join => {
                self.navigation.popover = None;
                Social::join_invite(self, n, window, cx);
            }
            Act::Play => {
                self.navigation.popover = None;
                self.play_from_invite(n, window, cx);
            }
            Act::Message => {
                self.navigation.popover = None;
                let user = n.actor.as_ref().map(|a| a.id.clone()).unwrap_or_default();
                Social::open_chat(self, &user, cx);
            }
            Act::View => {
                self.navigation.popover = None;
                Social::open_comment(self, n, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Act, acts, answered, expired, open_acts, other_game, words};
    use swofty_core::game::GameId;
    use swofty_core::social::{Notification, NotificationKind, UserCard};

    fn note(kind: NotificationKind, data: serde_json::Value) -> Notification {
        Notification {
            id: "n_1".into(),
            kind,
            at: 100,
            read: false,
            actor: Some(UserCard {
                id: "2".into(),
                handle: "jordi".into(),
                name: "Jordi".into(),
                ..UserCard::default()
            }),
            data,
        }
    }

    #[test]
    fn each_kind_says_who_did_what() {
        let request = words(&note(
            NotificationKind::FriendRequest,
            serde_json::json!({"request_id": "r_1"}),
        ));
        assert_eq!(request.unwrap().sentence, "Jordi sent you a friend request");
        let reply = words(&note(
            NotificationKind::CommentReply,
            serde_json::json!({"addon_name": "F1 1990", "excerpt": "Works now"}),
        ))
        .unwrap();
        assert_eq!(reply.sentence, "Jordi replied to your comment on F1 1990");
        assert_eq!(reply.detail.as_deref(), Some("\u{201c}Works now\u{201d}"));
        let invite = words(&note(
            NotificationKind::RoomInvite,
            serde_json::json!({"room": {"mode": "coop", "members": 1, "seats": 2}}),
        ))
        .unwrap();
        assert_eq!(invite.sentence, "Jordi invited you to their Co-op career");
        assert_eq!(invite.detail.as_deref(), Some("1/2 seats taken"));
        assert!(words(&note(NotificationKind::Other, serde_json::json!({}))).is_none());
    }

    #[test]
    fn a_publishing_invitation_asks_until_it_is_answered() {
        let mut invite = note(
            NotificationKind::CopublishInvite,
            serde_json::json!({"invite_id": "i", "addon_name": "F1 1990", "expires_at": 500, "open": true}),
        );
        assert_eq!(
            words(&invite).unwrap().sentence,
            "Jordi invited you to publish F1 1990 with them"
        );
        assert_eq!(open_acts(&invite), &[Act::Accept, Act::Decline]);
        assert!(answered(&invite).is_none());
        assert!(expired(&invite, 500));
        invite.data["answer"] = "pending".into();
        assert!(open_acts(&invite).is_empty());
        assert_eq!(answered(&invite), Some("Sending your answer…"));
        invite.data["answer"] = "accepted".into();
        assert!(open_acts(&invite).is_empty());
        assert_eq!(answered(&invite), Some("Accepted"));
        assert!(!expired(&invite, 500));
        for closed in [serde_json::json!({"open": false}), serde_json::json!({})] {
            let n = note(NotificationKind::CopublishInvite, closed);
            assert!(open_acts(&n).is_empty());
            assert_eq!(answered(&n), Some("Already answered or closed"));
        }
        for kind in [
            NotificationKind::CopublishAccepted,
            NotificationKind::CopublishDeclined,
            NotificationKind::CopublishRemoved,
            NotificationKind::CopublishLeft,
        ] {
            let n = note(kind, serde_json::json!({"addon_name": "F1 1990"}));
            assert!(words(&n).unwrap().sentence.contains("F1 1990"));
            assert_eq!(open_acts(&n), &[Act::View]);
        }
    }

    #[test]
    fn a_group_invitation_asks_like_a_publishing_one_and_the_rest_are_sentences() {
        let mut invite = note(
            NotificationKind::GroupInvite,
            serde_json::json!({"invite_id": "g", "group_name": "Venturi Studios", "expires_at": 500, "open": true}),
        );
        assert_eq!(
            words(&invite).unwrap().sentence,
            "Jordi invited you to join Venturi Studios"
        );
        assert_eq!(open_acts(&invite), &[Act::Accept, Act::Decline]);
        assert!(expired(&invite, 500));
        invite.data["answer"] = "declined".into();
        assert!(open_acts(&invite).is_empty());
        assert_eq!(answered(&invite), Some("Declined"));
        for (kind, sentence) in [
            (
                NotificationKind::GroupAccepted,
                "Jordi accepted your invitation to join Venturi Studios",
            ),
            (
                NotificationKind::GroupDeclined,
                "Jordi declined your invitation to join Venturi Studios",
            ),
            (
                NotificationKind::GroupRemoved,
                "Jordi removed you from Venturi Studios",
            ),
            (NotificationKind::GroupLeft, "Jordi left Venturi Studios"),
        ] {
            let n = note(kind, serde_json::json!({"group_name": "Venturi Studios"}));
            assert_eq!(words(&n).unwrap().sentence, sentence);
            assert!(open_acts(&n).is_empty() && answered(&n).is_none());
        }
    }

    #[test]
    fn a_nameless_actor_goes_by_their_handle() {
        let mut n = note(NotificationKind::FriendAccepted, serde_json::json!({}));
        if let Some(a) = n.actor.as_mut() {
            a.name.clear();
        }
        assert_eq!(words(&n).unwrap().sentence, "jordi accepted your friend request");
    }

    #[test]
    fn a_system_notice_shows_its_title_and_body() {
        let n = Notification {
            actor: None,
            ..note(
                NotificationKind::System,
                serde_json::json!({"title": "Maintenance", "body": "Back at 3 pm."}),
            )
        };
        let w = words(&n).unwrap();
        assert_eq!(
            (w.sentence.as_str(), w.detail.as_deref()),
            ("Maintenance", Some("Back at 3 pm."))
        );
    }

    #[test]
    fn every_kind_gets_the_buttons_the_spec_names() {
        assert_eq!(
            acts(NotificationKind::FriendRequest),
            &[Act::Accept, Act::Decline]
        );
        assert_eq!(
            acts(NotificationKind::RoomInvite),
            &[Act::Join, Act::DeclineInvite]
        );
        assert_eq!(acts(NotificationKind::FriendAccepted), &[Act::Message]);
        for kind in [
            NotificationKind::CommentOnAddon,
            NotificationKind::CommentReply,
            NotificationKind::CommentPinned,
        ] {
            assert_eq!(acts(kind), &[Act::View]);
        }
        assert_eq!(
            acts(NotificationKind::GameInvite),
            &[Act::Play, Act::DeclineInvite]
        );
        assert!(acts(NotificationKind::System).is_empty());
    }

    #[test]
    fn a_game_invite_names_the_game_and_runs_out_like_a_room_invite() {
        let invite = note(
            NotificationKind::GameInvite,
            serde_json::json!({"invite_id": "i_1", "game": "overcooked_2", "expires_at": 500}),
        );
        let w = words(&invite).unwrap();
        assert_eq!(
            (w.sentence.as_str(), w.detail),
            ("Jordi asked you to play Overcooked 2", None)
        );
        assert!(!expired(&invite, 499));
        assert!(expired(&invite, 500));
        assert!(
            words(&note(
                NotificationKind::GameInvite,
                serde_json::json!({"game": "minecraft"})
            ))
            .is_none(),
            "a game this launcher doesn't know is left out"
        );
        assert!(Act::Play.primary());
    }

    #[test]
    fn an_invite_expires_at_its_time_and_nothing_else_does() {
        let invite = note(
            NotificationKind::RoomInvite,
            serde_json::json!({"expires_at": 500}),
        );
        assert!(!expired(&invite, 499));
        assert!(expired(&invite, 500));
        let request = note(
            NotificationKind::FriendRequest,
            serde_json::json!({"expires_at": 1}),
        );
        assert!(!expired(&request, 500));
        assert!(!expired(
            &note(NotificationKind::RoomInvite, serde_json::json!({})),
            500
        ));
    }

    #[test]
    fn an_f1_manager_room_invite_says_shared_career() {
        let invite = note(
            NotificationKind::RoomInvite,
            serde_json::json!({"room": {"code": "F1M-AB12", "mode": "race", "game": "f1_manager_24"}}),
        );
        assert_eq!(
            words(&invite).unwrap().sentence,
            "Jordi invited you to F1 Manager 2024 \u{b7} shared career"
        );
    }

    #[test]
    fn a_comment_from_another_game_names_that_game() {
        let comment = note(
            NotificationKind::CommentOnAddon,
            serde_json::json!({"addon": "swofty.f1m-bahrain-reverse", "game": "f1_manager_24"}),
        );
        assert_eq!(
            other_game(&comment, GameId::F1_25, &[]),
            Some(GameId::F1Manager24)
        );
        assert_eq!(other_game(&comment, GameId::F1Manager24, &[]), None);
        let invite = note(
            NotificationKind::GameInvite,
            serde_json::json!({"game": "overcooked_2"}),
        );
        assert_eq!(
            other_game(&invite, GameId::F1_25, &[]),
            None,
            "a game invite's sentence names its game"
        );
    }
}
