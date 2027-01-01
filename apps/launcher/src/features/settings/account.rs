use std::path::Path;
use std::sync::Arc;

use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::social::Badge;
use swofty_i18n::{tr, trf};

use super::form::SettingRow;
use super::group::Group;
use crate::shell::Shell;
use crate::shell::account::Account;
use crate::shell::notices::Notification;
use crate::ui::face;
use crate::ui::theme::Palette;

const PICTURE_MAX_MB: u64 = 8;
const FACE: f32 = 72.;
const BANNER: f32 = 72.;
const HERO_PAD: f32 = 24.;

/// The name of a badge the launcher knows, shown next to the player's name.
fn badge_label(badge: Badge) -> Option<&'static str> {
    match badge {
        Badge::Staff => Some(tr("Staff")),
        Badge::Supporter => Some(tr("Supporter")),
        Badge::Creator => Some(tr("Creator")),
        Badge::Other => None,
    }
}

/// The full-width Discord login button in Discord's colour.
fn discord_button(on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let white = hsla(0., 0., 1., 1.);
    h_flex()
        .id("settings-login-discord")
        .h(px(38.))
        .px(px(16.))
        .gap(px(8.))
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .bg(rgb(crate::ui::discord::BLURPLE))
        .hover(|s| s.bg(rgb(crate::ui::discord::BLURPLE_HOVER)))
        .text_size(font_px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(white)
        .child(
            svg()
                .data(crate::ui::discord::LOGO)
                .size(px(16.))
                .text_color(white),
        )
        .child(tr("Continue with Discord"))
        .on_click(on_click)
}

/// Who the Account page shows as logged in: the session, or the mock player in a debug build with
/// `SWOFTY_SOCIAL_MOCK` and `SWOFTY_FAKE_SIGNED_IN`.
struct Who {
    id: String,
    name: String,
    how: String,
    email: bool,
    picture: Option<Arc<Image>>,
}

impl Shell {
    fn settings_who(&self) -> Option<Who> {
        if let Some(session) = self.account.session.as_ref() {
            return Some(Who {
                id: session.id.clone().unwrap_or_else(|| session.name.clone()),
                name: self.player_display_name()?,
                how: match &session.email {
                    Some(email) => trf!("Logged in with email as {email}", email = email),
                    None => tr("Logged in with Discord").to_owned(),
                },
                email: session.is_email(),
                picture: self.account.avatar.clone().filter(|_| session.avatar.is_some()),
            });
        }
        super::privacy::mock_signed_in().then(|| {
            let me = super::privacy::mock_profile();
            Who {
                id: me.user.id,
                name: me.user.name,
                how: tr("Logged in with Discord").to_owned(),
                email: false,
                picture: None,
            }
        })
    }

    pub(super) fn settings_account(&self, p: Palette, cx: &mut Context<Self>) -> Vec<Group> {
        let busy = self.account.busy || self.game_busy();
        let Some(who) = self.settings_who() else {
            return vec![self.settings_log_in(busy, p, cx)];
        };
        let handle = self.settings.social.handle();
        let badges = self.settings.social.badges();
        let ring = div().p(px(4.)).rounded_full().bg(p.surface).child(face(
            who.picture.as_ref(),
            &who.id,
            &who.name,
            FACE,
            p,
        ));
        let mut name_line = h_flex().gap(px(8.)).items_center().child(
            div()
                .truncate()
                .text_size(font_px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(who.name.clone()),
        );
        for label in badges.into_iter().filter_map(badge_label) {
            name_line = name_line.child(
                div()
                    .px(px(8.))
                    .py(px(1.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.16))
                    .border_1()
                    .border_color(p.accent.opacity(0.4))
                    .text_size(font_px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_hover)
                    .child(label),
            );
        }
        let mut lines = v_flex().min_w(px(240.)).gap(px(4.)).child(name_line);
        if let Some(handle) = &handle {
            lines = lines.child(
                div()
                    .truncate()
                    .text_size(font_px(14.))
                    .text_color(p.text)
                    .child(format!("@{handle}")),
            );
        }
        lines = lines.child(
            div()
                .truncate()
                .text_size(font_px(13.))
                .text_color(p.text_muted)
                .child(who.how.clone()),
        );
        let actions = h_flex()
            .gap(px(10.))
            .items_center()
            .child(
                Button::new("settings-edit-profile")
                    .primary()
                    .icon(IconName::UserPen)
                    .label(tr("Edit profile"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_own_profile(true, cx))),
            )
            .child(
                Button::new("settings-view-profile")
                    .outline()
                    .icon(IconName::UserRound)
                    .label(tr("View profile"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_own_profile(false, cx))),
            )
            .child(div().w(px(1.)).h(px(24.)).mx(px(4.)).bg(p.border_variant))
            .child(
                Button::new("settings-logout")
                    .ghost()
                    .icon(IconName::LogOut)
                    .label(tr("Log out"))
                    .disabled(busy)
                    .when(self.game_busy(), |b| {
                        b.tooltip(tr("Close the game to sign in or out"))
                    })
                    .on_click(cx.listener(|this, _, _, cx| Account::sign_out(this, cx))),
            );
        let card = v_flex()
            .w_full()
            .relative()
            .child(div().w_full().h(px(BANNER)).bg(linear_gradient(
                90.,
                linear_color_stop(p.accent.opacity(0.7), 0.),
                linear_color_stop(p.accent.opacity(0.06), 1.),
            )))
            .child(
                h_flex()
                    .w_full()
                    .pl(px(HERO_PAD + FACE + 8. + 20.))
                    .pr(px(HERO_PAD))
                    .pt(px(14.))
                    .pb(px(22.))
                    .gap(px(18.))
                    .items_center()
                    .flex_wrap()
                    .child(lines.flex_1())
                    .child(actions),
            )
            .child(
                div()
                    .absolute()
                    .left(px(HERO_PAD))
                    .top(px(BANNER - FACE / 2. - 4.))
                    .child(ring),
            );
        let card_text = format!(
            "{} {} {} {} {} {}",
            who.name,
            handle.unwrap_or_default(),
            who.how,
            tr("Edit profile"),
            tr("View profile"),
            tr("Log out")
        );

        let picture = if who.email {
            let has = who.picture.is_some();
            let working = self.account.picture_busy;
            let change = Button::new("settings-picture-change")
                .outline()
                .icon(IconName::Upload)
                .label(if working {
                    tr("Saving…")
                } else if has {
                    tr("Change")
                } else {
                    tr("Upload")
                })
                .disabled(working)
                .on_click(cx.listener(|this, _, window, cx| this.pick_picture(window, cx)));
            let row = SettingRow::new(tr("Profile picture"))
                .description(trf!(
                    "A PNG, JPEG, WebP or GIF up to {mb} MB, cropped to a square. Players see it next to your name.",
                    mb = PICTURE_MAX_MB
                ))
                .control(change);
            if has {
                row.control(
                    Button::new("settings-picture-remove")
                        .ghost()
                        .icon(IconName::Trash)
                        .label(tr("Remove"))
                        .disabled(working)
                        .on_click(cx.listener(|this, _, _, cx| Account::set_picture(this, None, cx))),
                )
            } else {
                row
            }
        } else {
            SettingRow::new(tr("Profile picture")).description(tr(
                "Your name and picture come from your Discord account and sync automatically in the background.",
            ))
        };

        vec![
            Group::new(tr("Logged in")).item(card_text, card).tall().full(),
            Group::new(tr("Picture")).row(picture).full(),
        ]
    }

    fn settings_log_in(&self, busy: bool, p: Palette, cx: &mut Context<Self>) -> Group {
        let discord = if busy {
            crate::ui::discord::locked_button("settings-login-discord", tr("Continue with Discord"), 38., 16.)
        } else {
            discord_button(cx.listener(|this, _, _, cx| Account::sign_in(this, cx)))
        };
        let card = v_flex()
            .w_full()
            .px(px(20.))
            .py(px(18.))
            .gap(px(14.))
            .child(
                v_flex()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(font_px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("Log in to Swofty Launcher")),
                    )
                    .child(
                        div()
                            .text_size(font_px(13.))
                            .text_color(p.text_muted)
                            .child(tr("Add friends, chat, join rooms and comment on addons.")),
                    ),
            )
            .child(
                h_flex().gap(px(10.)).flex_wrap().child(discord).child(
                    Button::new("settings-login-email")
                        .outline()
                        .h(px(38.))
                        .px(px(16.))
                        .icon(IconName::Mail)
                        .label(tr("Continue with email"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.open_email_login(window, cx))),
                ),
            )
            .when(self.game_busy(), |card| {
                card.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_muted)
                        .child(tr("Close the game to log in")),
                )
            });
        Group::new(tr("Not logged in"))
            .item(
                format!(
                    "{} {} {} {}",
                    tr("Not logged in"),
                    tr("Log in to Swofty Launcher"),
                    tr("Continue with Discord"),
                    tr("Continue with email")
                ),
                card,
            )
            .full()
    }

    pub(crate) fn pick_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.picture_busy {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Use picture").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { read_picture(&path) })
                .await;
            this.update(cx, |shell, cx| match read {
                Ok(bytes) => Account::set_picture(shell, Some(bytes), cx),
                Err(e) => {
                    shell.account.toasts.push(Notification::error(e));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn read_picture(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| trf!("Couldn't read the picture: {e}", e = e))?
        .len();
    if size > PICTURE_MAX_MB * 1024 * 1024 {
        return Err(trf!("That picture is over {mb} MB.", mb = PICTURE_MAX_MB));
    }
    std::fs::read(path).map_err(|e| trf!("Couldn't read the picture: {e}", e = e))
}

#[cfg(test)]
mod tests {
    use super::{PICTURE_MAX_MB, read_picture};

    #[test]
    fn a_picture_over_the_limit_is_refused_before_it_is_sent() {
        let dir = std::env::temp_dir().join(format!("swofty-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("small.png");
        std::fs::write(&small, b"\x89PNG").unwrap();
        assert_eq!(read_picture(&small).unwrap(), b"\x89PNG");

        let big = dir.join("big.png");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(PICTURE_MAX_MB * 1024 * 1024 + 1).unwrap();
        assert_eq!(read_picture(&big).unwrap_err(), "That picture is over 8 MB.");

        assert!(read_picture(&dir.join("missing.png")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
