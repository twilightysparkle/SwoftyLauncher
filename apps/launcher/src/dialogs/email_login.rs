use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::online::server::sign_in::{self, SignInError};
use swofty_i18n::{tr, trf};

use crate::shell::Shell;
use crate::shell::account::{Account, AccountChange};
use crate::shell::host::Host;
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Field, Overlay, Segmented};

pub(crate) const LOGO: &[u8] = include_bytes!("../../assets/email.svg");

const CLIENT_COOLDOWN: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmailLoginMode {
    Login,
    Register,
}

pub(crate) struct EmailLoginDialog {
    pub(crate) mode: EmailLoginMode,
    email: Entity<InputState>,
    password: Entity<InputState>,
    name: Entity<InputState>,
    error: Option<String>,
    cooldown_until: Option<Instant>,
    _cooldown_task: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EmailLoginDialog {
    pub(crate) fn cooldown_secs(&self) -> u64 {
        self.cooldown_until
            .and_then(|until| until.checked_duration_since(Instant::now()))
            .map(|d| d.as_secs() + u64::from(d.subsec_nanos() > 0))
            .unwrap_or(0)
    }
}

impl Shell {
    pub(crate) fn open_email_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.busy || self.account.session.is_some() {
            return;
        }
        if self.account.locked_while(self.game_busy()) {
            cx.notify();
            return;
        }
        self.navigation.popover = None;
        self.navigation.cursor = None;

        let email = cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Password"))
                .masked(true)
        });
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Display name")));

        let on_enter = |this: &mut Shell,
                        _: &Entity<InputState>,
                        ev: &InputEvent,
                        _: &mut Window,
                        cx: &mut Context<Shell>| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.submit_email_login(cx);
            }
        };
        let subs = vec![
            cx.subscribe_in(&email, window, on_enter),
            cx.subscribe_in(&password, window, on_enter),
            cx.subscribe_in(&name, window, on_enter),
        ];

        window.focus(&email.focus_handle(cx), cx);

        self.overlays.email_login = Some(EmailLoginDialog {
            mode: EmailLoginMode::Login,
            email,
            password,
            name,
            error: None,
            cooldown_until: None,
            _cooldown_task: None,
            _subs: subs,
        });
        cx.notify();
    }

    pub(crate) fn close_email_login(&mut self, cx: &mut Context<Self>) {
        if self.account.busy {
            return;
        }
        self.overlays.email_login = None;
        cx.notify();
    }

    fn set_email_login_mode(&mut self, mode: EmailLoginMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.account.busy {
            return;
        }
        let Some(dialog) = self.overlays.email_login.as_mut() else {
            return;
        };
        if dialog.mode != mode {
            dialog.mode = mode;
            dialog.error = None;
            let focus = match mode {
                EmailLoginMode::Login => dialog.email.focus_handle(cx),
                EmailLoginMode::Register => dialog.name.focus_handle(cx),
            };
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    fn start_email_cooldown(&mut self, duration: Duration, cx: &mut Context<Self>) {
        let until = Instant::now() + duration;
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let keep_going = this
                    .update(cx, |shell, cx| {
                        let Some(dialog) = shell.overlays.email_login.as_mut() else {
                            return false;
                        };
                        if dialog.cooldown_secs() == 0 {
                            dialog.cooldown_until = None;
                            cx.notify();
                            false
                        } else {
                            cx.notify();
                            true
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        if let Some(dialog) = self.overlays.email_login.as_mut() {
            dialog.cooldown_until = Some(until);
            dialog._cooldown_task = Some(task);
        }
    }

    fn submit_email_login(&mut self, cx: &mut Context<Self>) {
        if self.account.busy || self.account.session.is_some() {
            return;
        }
        if self.account.locked_while(self.game_busy()) {
            cx.notify();
            return;
        }
        let Some(dialog) = self.overlays.email_login.as_ref() else {
            return;
        };
        let remaining = dialog.cooldown_secs();
        if remaining > 0 {
            if let Some(d) = self.overlays.email_login.as_mut() {
                d.error = Some(trf!("Please wait {secs}s before trying again.", secs = remaining));
            }
            cx.notify();
            return;
        }

        let mode = dialog.mode;
        let email = dialog.email.read(cx).value().trim().to_owned();
        let password = dialog.password.read(cx).value().to_string();
        let name = dialog.name.read(cx).value().trim().to_owned();

        let validation_err = if mode == EmailLoginMode::Register && name.is_empty() {
            Some(tr("Enter a display name.").to_owned())
        } else if email.is_empty() || !looks_like_email(&email) {
            Some(tr("Enter a valid email address.").to_owned())
        } else if password.is_empty() {
            Some(tr("Enter your password.").to_owned())
        } else {
            None
        };

        if let Some(err) = validation_err {
            if let Some(d) = self.overlays.email_login.as_mut() {
                d.error = Some(err);
            }
            cx.notify();
            return;
        }

        if let Some(d) = self.overlays.email_login.as_mut() {
            d.error = None;
        }
        self.start_email_cooldown(CLIENT_COOLDOWN, cx);
        self.account.busy = true;
        let dir = self.store.root.clone();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    match mode {
                        EmailLoginMode::Login => sign_in::sign_in_with_email(&dir, &email, &password),
                        EmailLoginMode::Register => {
                            sign_in::register_with_email(&dir, &email, &password, &name)
                        }
                    }
                })
                .await;
            this.update(cx, |shell, cx| {
                match result {
                    Ok(session) => {
                        shell.overlays.email_login = None;
                        let (account, needs) = Host::<Account>::split(shell);
                        if account.finish_sign_in(Ok(session), needs.data) {
                            Account::sync_avatar(shell, cx);
                            Host::<Account>::changed(shell, AccountChange::Session, cx);
                        }
                    }
                    Err(SignInError::Banned(ban)) => {
                        shell.overlays.email_login = None;
                        let (account, needs) = Host::<Account>::split(shell);
                        account.finish_sign_in(Err(SignInError::Banned(ban)), needs.data);
                    }
                    Err(SignInError::RateLimited { message, retry_after }) => {
                        shell.account.busy = false;
                        if let Some(dialog) = shell.overlays.email_login.as_mut() {
                            dialog.error = Some(message);
                        }
                        shell.start_email_cooldown(Duration::from_secs(retry_after.max(1)), cx);
                    }
                    Err(SignInError::Failed(msg)) => {
                        shell.account.busy = false;
                        if let Some(dialog) = shell.overlays.email_login.as_mut() {
                            dialog.error = Some(msg);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn email_login_overlay(&self, p: Palette, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let dialog = self.overlays.email_login.as_ref()?;
        let is_register = dialog.mode == EmailLoginMode::Register;
        let busy = self.account.busy;
        let cooldown = dialog.cooldown_secs();

        let shell = cx.entity().downgrade();
        let mode_switch = Segmented::new("email-auth-mode", p)
            .item(tr("Log in"), !is_register, {
                let shell = shell.clone();
                move |window, cx| {
                    shell
                        .update(cx, |s, cx| {
                            s.set_email_login_mode(EmailLoginMode::Login, window, cx)
                        })
                        .ok();
                }
            })
            .item(tr("Create account"), is_register, {
                let shell = shell.clone();
                move |window, cx| {
                    shell
                        .update(cx, |s, cx| {
                            s.set_email_login_mode(EmailLoginMode::Register, window, cx)
                        })
                        .ok();
                }
            });

        let submit_label: SharedString = if busy {
            if is_register {
                tr("Creating account…").into()
            } else {
                tr("Signing in…").into()
            }
        } else if cooldown > 0 {
            trf!("Try again in {secs}s", secs = cooldown).into()
        } else if is_register {
            tr("Create account").into()
        } else {
            tr("Log in").into()
        };

        let title = if is_register {
            tr("Create an account")
        } else {
            tr("Log in with Email")
        };

        let dismiss_shell = cx.entity().downgrade();

        let card = v_flex()
            .w(px(420.))
            .max_w_full()
            .gap(px(16.))
            .p(px(28.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(36.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .bg(p.elevated)
                            .child(svg().data(LOGO).size(px(18.)).text_color(p.text)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(font_px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        Button::new("email-login-close")
                            .ghost()
                            .tap_sm()
                            .icon(IconName::X)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.close_email_login(cx))),
                    ),
            )
            .child(mode_switch)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .when(is_register, |d| {
                        d.child(Field::new(
                            tr("Display name"),
                            Input::new(&dialog.name).disabled(busy),
                        ))
                    })
                    .child(Field::new(tr("Email"), Input::new(&dialog.email).disabled(busy)))
                    .child(Field::new(
                        tr("Password"),
                        Input::new(&dialog.password).mask_toggle().disabled(busy),
                    )),
            )
            .when_some(dialog.error.clone(), |d, err| {
                d.child(
                    h_flex()
                        .w_full()
                        .p(px(10.))
                        .gap(px(8.))
                        .items_start()
                        .rounded(px(8.))
                        .bg(p.error.opacity(0.12))
                        .border_1()
                        .border_color(p.error.opacity(0.35))
                        .child(
                            Icon::new(IconName::CircleAlert)
                                .size(px(16.))
                                .text_color(p.error)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(font_px(13.))
                                .line_height(line_px(18.))
                                .text_color(p.error)
                                .child(err),
                        ),
                )
            })
            .child(
                Button::new("email-login-submit")
                    .primary()
                    .w_full()
                    .h(px(38.))
                    .label(submit_label)
                    .disabled(busy || cooldown > 0)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_email_login(cx))),
            );

        Some(
            Overlay::new("email-login-overlay")
                .below_title_bar()
                .on_dismiss(move |_, cx| {
                    dismiss_shell.update(cx, |s, cx| s.close_email_login(cx)).ok();
                })
                .child(card),
        )
    }
}

fn looks_like_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}
