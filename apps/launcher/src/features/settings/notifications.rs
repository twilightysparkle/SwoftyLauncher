//! Settings › Notifications: which social popups show. The choices are launcher prefs (`config.social_popups`).

use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use swofty_core::session::SocialPopups;
use swofty_i18n::tr;

use super::group::Group;
use crate::shell::Shell;
use crate::ui::form::SettingRow;

/// One popup toggle: its switch id, label, description, and the field it reads and writes.
struct Toggle {
    id: &'static str,
    label: &'static str,
    description: &'static str,
    field: fn(&mut SocialPopups) -> &mut bool,
}

fn kinds() -> [Toggle; 6] {
    [
        Toggle {
            id: "settings-popups-messages",
            label: tr("Messages"),
            description: tr("A friend sends you a message."),
            field: |s| &mut s.messages,
        },
        Toggle {
            id: "settings-popups-requests",
            label: tr("Friend requests"),
            description: tr("Someone asks to be your friend."),
            field: |s| &mut s.requests,
        },
        Toggle {
            id: "settings-popups-invites",
            label: tr("Room invites"),
            description: tr("A friend invites you to their room."),
            field: |s| &mut s.invites,
        },
        Toggle {
            id: "settings-popups-comments",
            label: tr("Comments on my addons"),
            description: tr("Someone comments on an addon you publish."),
            field: |s| &mut s.comments,
        },
        Toggle {
            id: "settings-popups-replies",
            label: tr("Replies to my comments"),
            description: tr("Someone replies to your comment, or a publisher pins it."),
            field: |s| &mut s.replies,
        },
        Toggle {
            id: "settings-popups-online",
            label: tr("Friends coming online"),
            description: tr("A friend opens the launcher. Off by default."),
            field: |s| &mut s.online,
        },
    ]
}

fn options() -> [Toggle; 2] {
    [
        Toggle {
            id: "settings-popups-mute-in-game",
            label: tr("Mute popups while playing"),
            description: tr("No popups while F1 25 runs. They still land in Notifications."),
            field: |s| &mut s.mute_in_game,
        },
        Toggle {
            id: "settings-popups-previews",
            label: tr("Show message text in popups"),
            description: tr("Turned off, a message popup only says who it is from."),
            field: |s| &mut s.previews,
        },
    ]
}

impl Shell {
    pub(super) fn settings_notifications(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let current = self.store.config().social_popups;
        let rows = |toggles: &[Toggle], group: Group, cx: &mut Context<Self>| {
            toggles.iter().fold(group, |group, t| {
                let field = t.field;
                let mut now = current.clone();
                let on = *field(&mut now);
                group.row(SettingRow::new(t.label).description(t.description).control(
                    Switch::new(t.id).checked(on).on_click(cx.listener(
                        move |this, on: &bool, window, cx| {
                            let on = *on;
                            this.set_social_popups(move |s| *field(s) = on, window, cx);
                        },
                    )),
                ))
            })
        };
        let popups = rows(&kinds(), Group::new(tr("Popups for")), cx);
        let options = rows(&options(), Group::new(tr("While you play")), cx);
        vec![popups, options]
    }
}

#[cfg(test)]
mod tests {
    use super::{SocialPopups, kinds, options};

    #[test]
    fn every_popup_preference_has_exactly_one_toggle() {
        let mut all_off = SocialPopups::default();
        for t in kinds().iter().chain(options().iter()) {
            *(t.field)(&mut all_off) = false;
        }
        assert_eq!(
            all_off,
            SocialPopups {
                messages: false,
                requests: false,
                invites: false,
                comments: false,
                replies: false,
                online: false,
                mute_in_game: false,
                previews: false,
            }
        );
        let ids: std::collections::BTreeSet<_> =
            kinds().iter().chain(options().iter()).map(|t| t.id).collect();
        assert_eq!(ids.len(), 8);
    }
}
