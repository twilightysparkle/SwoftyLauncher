//! Settings › Privacy & social: the four privacy choices saved on the player's server profile, the people they
//! blocked, and the Discord and ad choices. Privacy is read from `GET /v1/social/me` and saved with
//! `PATCH /v1/social/me {privacy}`; the blocked list comes from `GET /v1/social/friends`.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::ui::scale::{Hit, font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::server::api::{Api, ApiError};
use swofty_core::social::{Badge, Friends, Me, Privacy, Profile, ProfileEdit, Status, UserCard};
use swofty_i18n::{tr, trf};

use super::form::{Choice, Notice, SettingRow, segmented_enabled};
use super::group::Group;
use super::{Category, General};
use crate::shell::Shell;
use crate::shell::notices::Notification;
use crate::ui::face;
use crate::ui::theme::Palette;

const TIMEOUT: Duration = Duration::from_secs(15);
const EVERYONE: &str = "everyone";
const FRIENDS: &str = "friends";
const NOBODY: &str = "nobody";

/// Fake social data instead of the server, in debug builds only; `SWOFTY_SOCIAL_MOCK=offline` acts as if the
/// server had no social API.
pub(super) fn mock() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SWOFTY_SOCIAL_MOCK").is_some()
}

/// The mock player counts as logged in when `SWOFTY_FAKE_SIGNED_IN` is set too.
pub(super) fn mock_signed_in() -> bool {
    mock() && std::env::var_os("SWOFTY_FAKE_SIGNED_IN").is_some()
}

pub(super) fn mock_profile() -> Profile {
    Profile {
        user: UserCard {
            id: "873815509097918504".into(),
            handle: "swofty".into(),
            name: "Swofty".into(),
            accent: Some("#8b7fd6".into()),
            badges: vec![Badge::Staff, Badge::Creator],
            ..Default::default()
        },
        privacy: Some(Privacy::default()),
        status: Some(Status::Online),
        ..Default::default()
    }
}

fn mock_blocked() -> Vec<UserCard> {
    [
        ("mock-blocked-1", "lapspammer", "Lap Spammer"),
        ("email:0123456789abcdef01234567", "ghostcar_99", "Ghost Car"),
    ]
    .into_iter()
    .map(|(id, handle, name)| UserCard {
        id: id.into(),
        handle: handle.into(),
        name: name.into(),
        ..Default::default()
    })
    .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Load {
    #[default]
    Idle,
    Loading,
    Ready,
    Unavailable,
}

/// The player's own social profile and blocked list, as far as Settings needs them.
#[derive(Default)]
pub(super) struct SocialSettings {
    load: Load,
    token: Option<String>,
    profile: Option<Profile>,
    blocked: Vec<UserCard>,
    unblocking: BTreeSet<String>,
}

impl SocialSettings {
    pub(super) fn handle(&self) -> Option<String> {
        self.profile
            .as_ref()
            .map(|p| p.user.handle.clone())
            .filter(|h| !h.is_empty())
    }

    pub(super) fn badges(&self) -> Vec<Badge> {
        self.profile
            .as_ref()
            .map(|p| p.user.badges.clone())
            .unwrap_or_default()
    }

    fn privacy(&self) -> Option<Privacy> {
        self.profile
            .as_ref()
            .map(|p| p.privacy.clone().unwrap_or_default())
    }

    fn ready(profile: Profile, blocked: Vec<UserCard>) -> Self {
        Self {
            load: Load::Ready,
            token: None,
            profile: Some(profile),
            blocked,
            unblocking: BTreeSet::new(),
        }
    }

    /// Applies `change` to the privacy shown; the old and new values when something changed.
    fn change_privacy(&mut self, change: impl FnOnce(&mut Privacy)) -> Option<(Privacy, Privacy)> {
        let profile = self.profile.as_mut()?;
        let before = profile.privacy.clone().unwrap_or_default();
        let mut after = before.clone();
        change(&mut after);
        (after != before).then(|| {
            profile.privacy = Some(after.clone());
            (before, after)
        })
    }

    /// Puts `before` back after saving `tried` failed, unless a later change already replaced `tried`.
    fn undo_privacy(&mut self, tried: &Privacy, before: Privacy) {
        if let Some(profile) = self
            .profile
            .as_mut()
            .filter(|p| p.privacy.as_ref() == Some(tried))
        {
            profile.privacy = Some(before);
        }
    }

    fn finish_unblock(&mut self, id: &str, ok: bool) {
        self.unblocking.remove(id);
        if ok {
            self.blocked.retain(|u| u.id != id);
        }
    }

    /// Fetches the player's privacy and blocked list once per session; the mock data in mock mode.
    pub(super) fn load(shell: &mut Shell, cx: &mut Context<Shell>) {
        if mock() {
            let s = &mut shell.settings.social;
            if s.load == Load::Idle && mock_signed_in() {
                *s = if std::env::var("SWOFTY_SOCIAL_MOCK").as_deref() == Ok("offline") {
                    Self {
                        load: Load::Unavailable,
                        ..Self::default()
                    }
                } else {
                    Self::ready(mock_profile(), mock_blocked())
                };
            }
            return;
        }
        let token = shell.account.session.as_ref().map(|s| s.token.clone());
        let s = &mut shell.settings.social;
        let Some(token) = token else {
            if s.token.is_some() {
                *s = Self::default();
            }
            return;
        };
        if s.token.as_deref() == Some(token.as_str()) && s.load != Load::Idle {
            return;
        }
        *s = Self {
            load: Load::Loading,
            token: Some(token.clone()),
            ..Self::default()
        };
        cx.spawn(async move |this, cx| {
            let mut attempt = 0;
            let got = loop {
                let asked = token.clone();
                let result = cx.background_executor().spawn(async move { fetch(&asked) }).await;
                let Some(delay) = result.as_ref().err().and_then(|e| retry_delay(e, attempt)) else {
                    break result;
                };
                attempt += 1;
                cx.background_executor().timer(delay).await;
                if this
                    .update(cx, |shell, _| {
                        shell.settings.social.token.as_ref() == Some(&token)
                    })
                    .ok()
                    != Some(true)
                {
                    return;
                }
            };
            this.update(cx, |shell, cx| {
                let s = &mut shell.settings.social;
                if s.token.as_deref() != Some(token.as_str()) {
                    return;
                }
                match got {
                    Ok((profile, blocked)) => {
                        s.profile = Some(profile);
                        s.blocked = blocked;
                        s.load = Load::Ready;
                    }
                    Err(e) => {
                        crate::app::app_log::action("load privacy settings").failed(&e);
                        s.load = Load::Unavailable;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn retry(shell: &mut Shell, cx: &mut Context<Shell>) {
        shell.settings.social.load = Load::Idle;
        Self::load(shell, cx);
        cx.notify();
    }
}

/// A switch shown faded while it can't be changed, as the rows around it are.
fn dimmed(control: Switch, enabled: bool) -> Div {
    div().when(!enabled, |d| d.opacity(0.45)).child(control)
}

fn retry_delay(error: &ApiError, attempt: usize) -> Option<Duration> {
    let seconds = *[1, 3, 8].get(attempt)?;
    match error.status {
        0 | 408 | 500..=599 if error.retry_after.is_none_or(|after| after <= 30) => {
            Some(Duration::from_secs(seconds.max(error.retry_after.unwrap_or(0))))
        }
        _ => None,
    }
}

fn fetch(token: &str) -> Result<(Profile, Vec<UserCard>), ApiError> {
    let api = Api::new(token);
    let me: Me = api.get_json_within("/v1/social/me", TIMEOUT)?;
    let friends: Friends = api.get_json_within("/v1/social/friends", TIMEOUT)?;
    Ok((me.profile, friends.blocked))
}

/// `PATCH /v1/social/me` with only the privacy; the profile the server saved.
fn save_privacy(token: &str, privacy: &Privacy) -> Result<Profile, ApiError> {
    #[derive(serde::Deserialize)]
    struct Saved {
        profile: Profile,
    }
    let body = privacy_patch(privacy);
    let saved: Saved = Api::new(token).call_json("PATCH", "/v1/social/me", Some(&body))?;
    Ok(saved.profile)
}

fn privacy_patch(privacy: &Privacy) -> serde_json::Value {
    serde_json::to_value(ProfileEdit {
        privacy: Some(privacy.clone()),
        ..ProfileEdit::default()
    })
    .unwrap_or_default()
}

fn unblock(token: &str, id: &str) -> Result<(), ApiError> {
    Api::new(token)
        .call_json::<serde_json::Value>("DELETE", &format!("/v1/social/blocks/{id}"), None)
        .map(|_| ())
}

impl Shell {
    fn set_privacy(&mut self, change: impl FnOnce(&mut Privacy), cx: &mut Context<Self>) {
        let Some((before, after)) = self.settings.social.change_privacy(change) else {
            return;
        };
        cx.notify();
        if mock() {
            return;
        }
        let Some(token) = self.settings.social.token.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (asked, tried) = (token.clone(), after.clone());
            let saved = cx
                .background_executor()
                .spawn(async move { save_privacy(&asked, &tried) })
                .await;
            this.update(cx, |shell, cx| {
                let s = &mut shell.settings.social;
                if s.token.as_deref() != Some(token.as_str()) {
                    return;
                }
                match saved {
                    Ok(profile) if s.privacy().as_ref() == Some(&after) => s.profile = Some(profile),
                    Ok(_) => {}
                    Err(e) => {
                        s.undo_privacy(&after, before);
                        shell.account.toasts.push(Notification::error(trf!(
                            "Couldn't save your privacy settings: {e}",
                            e = e
                        )));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn unblock_user(&mut self, id: String, cx: &mut Context<Self>) {
        let s = &mut self.settings.social;
        if !s.unblocking.insert(id.clone()) {
            return;
        }
        cx.notify();
        if mock() {
            s.finish_unblock(&id, true);
            return;
        }
        let Some(token) = s.token.clone() else {
            s.finish_unblock(&id, false);
            return;
        };
        cx.spawn(async move |this, cx| {
            let (asked, who) = (token.clone(), id.clone());
            let done = cx
                .background_executor()
                .spawn(async move { unblock(&asked, &who) })
                .await;
            this.update(cx, |shell, cx| {
                let s = &mut shell.settings.social;
                if s.token.as_deref() != Some(token.as_str()) {
                    return;
                }
                s.finish_unblock(&id, done.is_ok());
                if let Err(e) = done {
                    shell
                        .account
                        .toasts
                        .push(Notification::error(trf!("Couldn't unblock them: {e}", e = e)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn settings_privacy(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let signed_in = self.account.session.is_some() || mock_signed_in();
        let mut groups = if signed_in {
            self.privacy_groups(p, cx)
        } else {
            vec![
                Group::new(tr("Friends and messages")).row(
                    SettingRow::new(tr("Log in to manage privacy"))
                        .description(tr(
                            "Who can send you friend requests and messages, and what friends see, are saved to your account.",
                        ))
                        .control(
                            Button::new("settings-privacy-login")
                                .primary()
                                .icon(IconName::LogIn)
                                .label(tr("Log in"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.category = Category::General(General::Account);
                                    cx.notify();
                                })),
                        ),
                ),
            ]
        };
        groups.push(self.privacy_outside(cx));
        groups
    }

    fn privacy_groups(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let s = &self.settings.social;
        let ready = s.load == Load::Ready;
        let privacy = s.privacy().unwrap_or_default();
        let shell = cx.entity().downgrade();
        let choice = |label: &'static str, selected: bool, set: fn(&mut Privacy)| {
            let shell = shell.clone();
            Choice::new(label, selected, move |_, cx| {
                shell.update(cx, |s, cx| s.set_privacy(set, cx)).ok();
            })
        };
        let requests = segmented_enabled(
            "settings-privacy-requests",
            vec![
                choice(tr("Everyone"), privacy.requests != NOBODY, |p| {
                    p.requests = EVERYONE.into()
                }),
                choice(tr("Nobody"), privacy.requests == NOBODY, |p| {
                    p.requests = NOBODY.into()
                }),
            ],
            ready,
            p,
        );
        let messages = segmented_enabled(
            "settings-privacy-messages",
            vec![
                choice(tr("Friends"), privacy.messages != NOBODY, |p| {
                    p.messages = FRIENDS.into()
                }),
                choice(tr("Nobody"), privacy.messages == NOBODY, |p| {
                    p.messages = NOBODY.into()
                }),
            ],
            ready,
            p,
        );
        let activity = Switch::new("settings-privacy-activity")
            .checked(privacy.activity)
            .disabled(!ready)
            .on_click(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.set_privacy(move |p| p.activity = on, cx);
            }));
        let room_join = Switch::new("settings-privacy-room-join")
            .checked(privacy.room_join != NOBODY)
            .disabled(!ready)
            .on_click(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.set_privacy(
                    move |p| p.room_join = if on { FRIENDS } else { NOBODY }.into(),
                    cx,
                );
            }));
        let mut friends = Group::new(tr("Friends and messages"));
        match s.load {
            Load::Idle | Load::Loading => {
                let text = tr("Loading your privacy settings…");
                friends = friends.item(text, Notice::note(text));
            }
            Load::Unavailable => {
                let text =
                    tr("Privacy settings aren't available right now. They are saved on Swofty's server.");
                friends = friends
                    .action(
                        Button::new("settings-privacy-retry")
                            .tap_sm()
                            .outline()
                            .icon(IconName::RefreshCw)
                            .label(tr("Retry"))
                            .on_click(cx.listener(|this, _, _, cx| SocialSettings::retry(this, cx))),
                    )
                    .item(text, Notice::note(text));
            }
            Load::Ready => {}
        }
        let friends = friends
            .row(
                SettingRow::new(tr("Who can send me friend requests"))
                    .description(tr("Turned to Nobody, people can't ask to be your friend."))
                    .control(requests),
            )
            .row(
                SettingRow::new(tr("Who can message me"))
                    .description(tr("Only friends can message you. Nobody turns messages off."))
                    .control(messages),
            )
            .row(
                SettingRow::new(tr("Share what I'm doing"))
                    .description(tr("Friends see what you're playing and which room you're in."))
                    .control(dimmed(activity, ready)),
            )
            .row(
                SettingRow::new(tr("Friends can join my room"))
                    .description(tr(
                        "Friends can join your room from the Friends page without an invite.",
                    ))
                    .control(dimmed(room_join, ready)),
            );
        vec![friends, self.privacy_blocked(ready, p, cx)]
    }

    fn privacy_blocked(&self, ready: bool, p: Palette, cx: &mut Context<Self>) -> Group {
        let s = &self.settings.social;
        let group = Group::new(tr("Blocked people"));
        if !ready {
            let title = if s.load == Load::Unavailable {
                tr("Not available right now")
            } else {
                tr("Loading…")
            };
            return group.row(SettingRow::new(title).description(tr(
                "The people you blocked show here once your privacy settings load.",
            )));
        }
        if s.blocked.is_empty() {
            return group.row(SettingRow::new(tr("You haven't blocked anyone")).description(tr(
                "People you block can't message you, send you friend requests or see you online.",
            )));
        }
        s.blocked.iter().fold(group, |group, user| {
            let busy = s.unblocking.contains(&user.id);
            let id = user.id.clone();
            let row = h_flex()
                .w_full()
                .px(px(22.))
                .py(px(14.))
                .gap(px(12.))
                .items_center()
                .child(face(None, &user.id, &user.name, 32., p))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(1.))
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(user.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(format!("@{}", user.handle)),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("settings-unblock-{}", user.id)))
                        .outline()
                        .label(if busy { tr("Unblocking…") } else { tr("Unblock") })
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| this.unblock_user(id.clone(), cx))),
                );
            group.item(
                format!(
                    "{} {} {} {}",
                    tr("Blocked"),
                    user.name,
                    user.handle,
                    tr("Unblock")
                ),
                row,
            )
        })
    }

    /// Discord Rich Presence and the ad privacy choices: what the launcher shares outside Swofty.
    fn privacy_outside(&self, cx: &mut Context<Self>) -> Group {
        let discord_available = self.discord_presence.available();
        let discord_presence = Switch::new("settings-discord-rich-presence")
            .checked(self.prefs.discord_rich_presence)
            .disabled(!discord_available && !self.prefs.discord_rich_presence)
            .on_click(cx.listener(|this, on: &bool, window, cx| {
                this.set_discord_rich_presence(*on, window, cx);
            }));
        let ad_privacy = self.ads.on().then(|| {
            SettingRow::new(tr("Ad privacy choices"))
                .description(tr("Choose how ads in the launcher may use your data"))
                .control(
                    Button::new("settings-ad-privacy")
                        .outline()
                        .label(tr("Change"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_ad_privacy(window, cx))),
                )
        });
        let title = if ad_privacy.is_some() {
            tr("Discord and ads")
        } else {
            tr("Discord")
        };
        Group::new(title)
            .row(
                SettingRow::new(tr("Discord Rich Presence"))
                    .description(if discord_available {
                        tr("Show the launcher or the game you started from it on your Discord profile")
                    } else {
                        tr("This build needs a Discord application ID to show activity")
                    })
                    .control(discord_presence),
            )
            .maybe(ad_privacy)
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiError, Duration, retry_delay};
    #[test]
    fn privacy_retries_only_transient_failures_with_a_limit() {
        let mut e = ApiError::network("offline");
        assert_eq!(retry_delay(&e, 0), Some(Duration::from_secs(1)));
        e.status = 503;
        e.retry_after = Some(10);
        assert_eq!(retry_delay(&e, 1), Some(Duration::from_secs(10)));
        assert_eq!(retry_delay(&e, 3), None);
        e.retry_after = Some(31);
        assert_eq!(retry_delay(&e, 1), None);
        e.retry_after = None;
        e.status = 401;
        assert_eq!(retry_delay(&e, 0), None);
    }

    use super::{Load, NOBODY, SocialSettings, mock_blocked, mock_profile, privacy_patch};
    use swofty_core::social::Privacy;

    #[test]
    fn a_privacy_change_shows_at_once_and_a_failed_save_puts_it_back() {
        let mut s = SocialSettings::ready(mock_profile(), Vec::new());
        assert_eq!(s.load, Load::Ready);
        assert_eq!(s.change_privacy(|p| p.activity = true), None);
        let (before, after) = s.change_privacy(|p| p.requests = NOBODY.into()).unwrap();
        assert_eq!(before, Privacy::default());
        assert_eq!(s.privacy().unwrap().requests, "nobody");
        s.undo_privacy(&after, before.clone());
        assert_eq!(s.privacy().unwrap(), Privacy::default());
    }

    #[test]
    fn a_failed_save_keeps_a_newer_change() {
        let mut s = SocialSettings::ready(mock_profile(), Vec::new());
        let (before, tried) = s.change_privacy(|p| p.activity = false).unwrap();
        s.change_privacy(|p| p.messages = NOBODY.into()).unwrap();
        s.undo_privacy(&tried, before);
        let now = s.privacy().unwrap();
        assert!(!now.activity);
        assert_eq!(now.messages, "nobody");
    }

    #[test]
    fn nothing_changes_without_a_profile() {
        let mut s = SocialSettings::default();
        assert_eq!(s.change_privacy(|p| p.activity = false), None);
        assert_eq!(s.handle(), None);
    }

    #[test]
    fn unblocking_removes_the_person_only_when_the_server_agreed() {
        let mut s = SocialSettings::ready(mock_profile(), mock_blocked());
        let id = s.blocked[0].id.clone();
        s.unblocking.insert(id.clone());
        s.finish_unblock(&id, false);
        assert_eq!(s.blocked.len(), 2);
        assert!(s.unblocking.is_empty());
        s.unblocking.insert(id.clone());
        s.finish_unblock(&id, true);
        assert_eq!(s.blocked.len(), 1);
        assert!(s.blocked.iter().all(|u| u.id != id));
        assert_eq!(s.handle().as_deref(), Some("swofty"));
    }

    #[test]
    fn the_privacy_patch_sends_only_the_privacy() {
        let body = privacy_patch(&Privacy {
            requests: "nobody".into(),
            ..Privacy::default()
        });
        let object = body.as_object().unwrap();
        assert_eq!(object.len(), 1);
        assert_eq!(body["privacy"]["requests"], "nobody");
        assert_eq!(body["privacy"]["messages"], "friends");
        assert_eq!(body["privacy"]["activity"], true);
        assert_eq!(body["privacy"]["room_join"], "friends");
    }
}
