use std::path::Path;

use crate::ui::scale::{Hit, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::shell::account::Account;
use crate::shell::notices::Notification;
use crate::ui::avatar;
use crate::ui::form::{SettingRow, SettingsSection};
use crate::ui::theme::Palette;

const PICTURE_MAX_MB: u64 = 8;
const FACE: f32 = 56.;

impl Shell {
    pub(super) fn settings_account(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.account.busy || self.game_busy();
        let Some(session) = self.account.session.as_ref() else {
            return SettingsSection::new(tr("Account"))
                .row(
                    SettingRow::new(tr("Not logged in"))
                        .description(tr(
                            "Log in with Discord, or with an email account. An email account picks its own profile picture here.",
                        ))
                        .control(
                            Button::new("settings-login-discord")
                                .outline()
                                .tap_sm()
                                .label(tr("Log in with Discord"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| Account::sign_in(this, cx))),
                        )
                        .control(
                            Button::new("settings-login-email")
                                .outline()
                                .tap_sm()
                                .label(tr("Log in with Email"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, window, cx| this.open_email_login(window, cx))),
                        ),
                )
                .into_any_element();
        };

        let how = match &session.email {
            Some(email) => trf!("Logged in with email as {email}", email = email),
            None => tr("Logged in with Discord").to_owned(),
        };
        let face = match &self.account.avatar {
            Some(image) if session.avatar.is_some() => div()
                .size(px(FACE))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                .child(
                    img(image.clone())
                        .size_full()
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element(),
            _ => avatar(&session.name, FACE, p)
                .rounded_full()
                .flex_shrink_0()
                .into_any_element(),
        };
        let who = h_flex()
            .w_full()
            .px(px(20.))
            .py(px(16.))
            .gap(px(16.))
            .items_center()
            .child(face)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(session.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(p.text_muted)
                            .child(how),
                    ),
            )
            .child(
                Button::new("settings-logout")
                    .outline()
                    .tap_sm()
                    .icon(IconName::LogOut)
                    .label(tr("Log out"))
                    .disabled(busy)
                    .when(self.game_busy(), |b| {
                        b.tooltip(tr("Close the game to sign in or out"))
                    })
                    .on_click(cx.listener(|this, _, _, cx| Account::sign_out(this, cx))),
            );

        let picture = if session.is_email() {
            let has = session.avatar.is_some();
            let working = self.account.picture_busy;
            let change = Button::new("settings-picture-change")
                .outline()
                .tap_sm()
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
                        .tap_sm()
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
                "Your name and picture come from your Discord account. After you change your Discord picture, log out and log in again to show it here.",
            ))
        };

        SettingsSection::new(tr("Account"))
            .row(who)
            .row(picture)
            .into_any_element()
    }

    fn pick_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
