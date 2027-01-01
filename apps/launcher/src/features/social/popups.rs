//! Which social events pop up a card, and posting it: new messages, friend requests and acceptances, room and
//! game invites, comments and friends coming online, each behind its Settings › Notifications switch, all held
//! back while the player is busy.

use gpui_kit::*;
use swofty_core::session::SocialPopups;
use swofty_core::social::{NotificationKind, UserCard};
use swofty_i18n::{tr, trf};

use super::Social;
use super::invite::invited_game;
use super::state::Arrived;
use crate::shell::Shell;
use crate::shell::notices::{Toast, ToastKind, post_toast};
use crate::shell::topbar::answerable;

/// What a popup's buttons do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Act {
    /// Reply: opens the conversation with this friend.
    Reply(String),
    /// Message: opens the conversation with this friend.
    Message(String),
    /// Accept and Decline on this friend request.
    Request(String),
    /// Join and Decline on this room invite.
    Invite(swofty_core::social::Notification),
    /// Play and Decline on this game invite.
    Play(swofty_core::social::Notification),
    /// View: opens the comment, or for a publishing notification the addon's page.
    Comment(swofty_core::social::Notification),
    /// Accept and Decline on this invitation to publish.
    Invitation(swofty_core::social::Notification),
    None,
}

/// A popup card: what it is about, the picture and name of who it is from, its line, and its buttons.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Popup {
    pub(crate) kind: ToastKind,
    pub(crate) avatar: Option<String>,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) act: Act,
}

fn name_of(user: Option<&UserCard>) -> String {
    user.map(|u| {
        if u.name.is_empty() {
            u.handle.clone()
        } else {
            u.name.clone()
        }
    })
    .unwrap_or_default()
}

/// The popup for what arrived, if any: none while `quiet` (do not disturb, or the game is running with popups
/// muted), none for a message in the conversation on screen, none for a kind switched off.
pub(crate) fn popup_for(
    arrived: &Arrived,
    prefs: &SocialPopups,
    quiet: bool,
    open: Option<&str>,
) -> Option<Popup> {
    if quiet {
        return None;
    }
    match arrived {
        Arrived::Dm { from, message } => {
            if !prefs.messages || open == Some(from.id.as_str()) {
                return None;
            }
            Some(Popup {
                kind: ToastKind::Message,
                avatar: from.avatar.clone(),
                title: name_of(Some(from)),
                body: if prefs.previews {
                    message.body.clone()
                } else {
                    tr("Sent you a message").to_owned()
                },
                act: Act::Reply(from.id.clone()),
            })
        }
        Arrived::FriendOnline(user) => prefs.online.then(|| Popup {
            kind: ToastKind::FriendOnline,
            avatar: user.avatar.clone(),
            title: name_of(Some(user)),
            body: tr("Is online").to_owned(),
            act: Act::Message(user.id.clone()),
        }),
        Arrived::Notification(n) => {
            let actor = n.actor.as_ref();
            let who = name_of(actor);
            let text = |key: &str| {
                n.data
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let (on, kind, body, act) = match n.kind {
                NotificationKind::FriendRequest => (
                    prefs.requests,
                    ToastKind::FriendRequest,
                    tr("Sent you a friend request").to_owned(),
                    Act::Request(text("request_id")),
                ),
                NotificationKind::FriendAccepted => (
                    prefs.requests,
                    ToastKind::FriendAccepted,
                    tr("Accepted your friend request").to_owned(),
                    actor.map_or(Act::None, |a| Act::Message(a.id.clone())),
                ),
                NotificationKind::RoomInvite => (
                    prefs.invites,
                    ToastKind::RoomInvite,
                    invite_line(n),
                    Act::Invite(n.clone()),
                ),
                NotificationKind::CommentOnAddon => (
                    prefs.comments,
                    ToastKind::Comment,
                    trf!("Commented on {addon}", addon = text("addon_name")),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CommentReply => (
                    prefs.replies,
                    ToastKind::Comment,
                    trf!("Replied to your comment on {addon}", addon = text("addon_name")),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CommentPinned => (
                    prefs.comments,
                    ToastKind::Comment,
                    trf!("Pinned your comment on {addon}", addon = text("addon_name")),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::GameInvite => (
                    prefs.invites,
                    ToastKind::GameInvite,
                    trf!("Asked you to play {game}", game = invited_game(n)?.info().name),
                    Act::Play(n.clone()),
                ),
                NotificationKind::AddonInvite => (
                    prefs.invites,
                    ToastKind::GameInvite,
                    trf!(
                        "Invited you to {addon} in {game}",
                        addon = n.data["addon"]["name"].as_str().unwrap_or_default(),
                        game = invited_game(n)?.info().name
                    ),
                    Act::Play(n.clone()),
                ),
                NotificationKind::CopublishInvite | NotificationKind::GroupInvite if !answerable(n) => {
                    return None;
                }
                NotificationKind::CopublishInvite if !text("group_name").is_empty() => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Invited {group} to publish {addon}",
                        group = text("group_name"),
                        addon = text("addon_name")
                    ),
                    Act::Invitation(n.clone()),
                ),
                NotificationKind::CopublishInvite => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!("Invited you to publish {addon}", addon = text("addon_name")),
                    Act::Invitation(n.clone()),
                ),
                NotificationKind::GroupInvite => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!("Invited you to join {group}", group = text("group_name")),
                    Act::Invitation(n.clone()),
                ),
                NotificationKind::GroupAccepted => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Accepted your invitation to join {group}",
                        group = text("group_name")
                    ),
                    Act::None,
                ),
                NotificationKind::GroupDeclined => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Declined your invitation to join {group}",
                        group = text("group_name")
                    ),
                    Act::None,
                ),
                NotificationKind::GroupRemoved => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!("Removed you from {group}", group = text("group_name")),
                    Act::None,
                ),
                NotificationKind::GroupLeft => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!("Left {group}", group = text("group_name")),
                    Act::None,
                ),
                NotificationKind::CopublishAccepted => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Accepted your invitation to publish {addon}",
                        addon = text("addon_name")
                    ),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CopublishDeclined => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Declined your invitation to publish {addon}",
                        addon = text("addon_name")
                    ),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CopublishRemoved if !text("group_name").is_empty() => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Removed {group} as a publisher of {addon}",
                        group = text("group_name"),
                        addon = text("addon_name")
                    ),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CopublishRemoved => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!(
                        "Removed you as a publisher of {addon}",
                        addon = text("addon_name")
                    ),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::CopublishLeft => (
                    prefs.requests,
                    ToastKind::Publishing,
                    trf!("Stopped publishing {addon}", addon = text("addon_name")),
                    Act::Comment(n.clone()),
                ),
                NotificationKind::System | NotificationKind::Other => return None,
            };
            on.then(|| Popup {
                kind,
                avatar: actor.and_then(|a| a.avatar.clone()),
                title: who,
                body,
                act,
            })
        }
    }
}

/// The line of a room invite popup: "Invited you to their Co-op career" or "Invited you to a race room · 6/10".
fn invite_line(n: &swofty_core::social::Notification) -> String {
    let room = n.data.get("room");
    let field = |key: &str| room.and_then(|r| r.get(key));
    let shared = room
        .and_then(|r| serde_json::from_value::<swofty_core::social::RoomRef>(r.clone()).ok())
        .is_some_and(|r| r.shared_career());
    if shared {
        return trf!("Invited you to {kind}", kind = super::format::shared_career());
    }
    if field("mode").and_then(serde_json::Value::as_str) == Some("coop") {
        return tr("Invited you to their Co-op career").to_owned();
    }
    match (
        field("members").and_then(serde_json::Value::as_u64),
        field("seats").and_then(serde_json::Value::as_u64),
    ) {
        (Some(members), Some(seats)) => trf!(
            "Invited you to a race room · {members}/{seats}",
            members = members,
            seats = seats
        ),
        _ => tr("Invited you to their race room").to_owned(),
    }
}

/// Shows `popup` as a social toast with its buttons.
pub(crate) fn post(popup: Popup, cx: &mut Context<Shell>) {
    let shell = cx.entity().downgrade();
    let toast = Toast {
        avatar: popup.avatar,
        ..Toast::new(popup.kind, popup.title, popup.body)
    };
    let chat = |label: &'static str, id: String| {
        let shell = shell.clone();
        move |toast: Toast| {
            toast.action(label, move |_, cx| {
                shell.update(cx, |s, cx| Social::open_chat(s, &id, cx)).ok();
            })
        }
    };
    let toast = match popup.act {
        Act::None => toast,
        Act::Reply(id) => chat(tr("Reply"), id)(toast),
        Act::Message(id) => chat(tr("Message"), id)(toast),
        Act::Request(id) => {
            let (accept, decline) = (shell.clone(), shell);
            let other = id.clone();
            toast
                .action(tr("Accept"), move |_, cx| {
                    accept.update(cx, |s, cx| s.social.accept_request(&id, cx)).ok();
                })
                .action(tr("Decline"), move |_, cx| {
                    decline
                        .update(cx, |s, cx| s.social.decline_request(&other, cx))
                        .ok();
                })
        }
        Act::Invite(n) => {
            let (join, decline) = (shell.clone(), shell);
            let other = n.clone();
            toast
                .action(tr("Join"), move |window, cx| {
                    join.update(cx, |s, cx| Social::join_invite(s, &n, window, cx))
                        .ok();
                })
                .action(tr("Decline"), move |_, cx| {
                    decline
                        .update(cx, |s, cx| s.social.decline_invite(&other, cx))
                        .ok();
                })
        }
        Act::Play(n) => {
            let (play, decline) = (shell.clone(), shell);
            let other = n.clone();
            toast
                .action(tr("Play"), move |window, cx| {
                    play.update(cx, |s, cx| s.play_from_invite(&n, window, cx)).ok();
                })
                .action(tr("Decline"), move |_, cx| {
                    decline
                        .update(cx, |s, cx| s.social.decline_invite(&other, cx))
                        .ok();
                })
        }
        Act::Invitation(n) => {
            let (accept, decline) = (shell.clone(), shell);
            let other = n.clone();
            toast
                .action(tr("Accept"), move |_, cx| {
                    accept.update(cx, |s, cx| s.answer_invitation(&n, true, cx)).ok();
                })
                .action(tr("Decline"), move |_, cx| {
                    decline
                        .update(cx, |s, cx| s.answer_invitation(&other, false, cx))
                        .ok();
                })
        }
        Act::Comment(n) => toast.action(tr("View"), move |window, cx| {
            shell
                .update(cx, |s, cx| Social::open_comment(s, &n, window, cx))
                .ok();
        }),
    };
    post_toast(toast, cx);
}
