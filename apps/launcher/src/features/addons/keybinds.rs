use crate::shell::Shell;
use crate::ui::kit::{heading, muted};
use crate::ui::scale::{Hit, ctl, font_px, px};
use crate::ui::theme::Palette;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::{Duration, Instant};
use swofty_core::addons::settings::keybind_states;
use swofty_core::manifest::{AddonManifest, AddonOption};
use swofty_i18n::{tr, trf};

pub(super) struct Capture {
    profile: String,
    addon: String,
    id: String,
    title: String,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    started: Instant,
    held: u32,
    conflict: Option<(String, String)>,
    unsupported: bool,
}

fn keyboard(name: &str) -> Option<String> {
    let key = match name {
        "backspace" | "delete" => return Some("none".into()),
        "pageup" => "Page Up",
        "pagedown" => "Page Down",
        "capslock" => "Caps Lock",
        "control" => "Ctrl",
        "return" => "Enter",
        " " => "Space",
        other => other,
    };
    keybind_states()
        .iter()
        .find(|s| s.text.eq_ignore_ascii_case(key) && s.value.as_str().is_some_and(|v| v.starts_with("key.")))
        .and_then(|s| s.value.as_str())
        .map(str::to_owned)
}

fn pad_button(mask: u32) -> Option<&'static str> {
    [
        (1, "pad.up"),
        (2, "pad.down"),
        (4, "pad.left"),
        (8, "pad.right"),
        (16, "pad.start"),
        (32, "pad.back"),
        (64, "pad.ls"),
        (128, "pad.rs"),
        (256, "pad.lb"),
        (512, "pad.rb"),
        (4096, "pad.a"),
        (8192, "pad.b"),
        (16384, "pad.x"),
        (32768, "pad.y"),
        (65536, "pad.lt"),
        (131072, "pad.rt"),
    ]
    .into_iter()
    .find(|(bit, _)| mask & bit != 0)
    .map(|(_, label)| label)
}

#[cfg(windows)]
fn pad_buttons() -> u32 {
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    let mut held = 0;
    for slot in 0..4 {
        let mut state = XINPUT_STATE::default();
        // SAFETY: XInput writes one state into this live stack allocation.
        if unsafe { XInputGetState(slot, &mut state) } == 0 {
            let p = state.Gamepad;
            held |= u32::from(p.wButtons.0)
                | (u32::from(p.bLeftTrigger >= 128) << 16)
                | (u32::from(p.bRightTrigger >= 128) << 17);
        }
    }
    held
}

#[cfg(not(windows))]
fn pad_buttons() -> u32 {
    0
}

fn group(token: &str) -> &'static str {
    if token.starts_with("mouse.") || token.starts_with("wheel.") {
        return tr("Mouse");
    }
    if token.starts_with("pad.") {
        return tr("Controller");
    }
    match token.strip_prefix("key.").and_then(|s| s.parse::<u8>().ok()) {
        Some(48..=57 | 65..=90) => tr("Letters and numbers"),
        Some(96..=111) => tr("Number pad"),
        Some(112..=135) => tr("Function keys"),
        _ => tr("Other keys"),
    }
}

impl Shell {
    pub(super) fn binding_control(
        &self,
        m: &AddonManifest,
        o: &AddonOption,
        value: &serde_json::Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = format!("{}-{}", m.id, o.id);
        let label = o.text(value);
        let disabled = self.vanilla();
        let (addon, id) = (m.id.clone(), o.id.clone());
        let (a, b) = (addon.clone(), id.clone());
        let shell = cx.entity().downgrade();
        let current = value.clone();
        h_flex()
            .gap(px(6.))
            .child(
                Button::new(SharedString::from(format!("bind-{key}")))
                    .outline()
                    .tap_sm()
                    .label(label)
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.capture_binding(&a, &b, None, window, cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("pick-{key}")))
                    .outline()
                    .tap_sm()
                    .label(tr("Pick"))
                    .dropdown_caret(true)
                    .disabled(disabled)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, window, cx| {
                        let choose = {
                            let (shell, addon, id, current) =
                                (shell.clone(), addon.clone(), id.clone(), current.clone());
                            move |label: String, token: String| {
                                let (shell, addon, id) = (shell.clone(), addon.clone(), id.clone());
                                PopupMenuItem::new(label)
                                    .checked(current == token.as_str())
                                    .on_click(move |_, window, cx| {
                                        shell
                                            .update(cx, |this, cx| {
                                                this.capture_binding(&addon, &id, Some(&token), window, cx)
                                            })
                                            .ok();
                                    })
                            }
                        };
                        menu = menu.item(choose(tr("Unassigned").into(), "none".into()));
                        for category in [
                            tr("Mouse"),
                            tr("Controller"),
                            tr("Letters and numbers"),
                            tr("Number pad"),
                            tr("Function keys"),
                            tr("Other keys"),
                        ] {
                            let choose = choose.clone();
                            menu = menu.submenu(category, window, cx, move |mut sub, _, _| {
                                for item in keybind_states() {
                                    let Some(token) = item.value.as_str() else {
                                        continue;
                                    };
                                    if token != "none" && group(token) == category {
                                        sub = sub.item(choose(item.text.clone(), token.into()));
                                    }
                                }
                                sub
                            });
                        }
                        menu
                    }),
            )
            .into_any_element()
    }

    fn capture_binding(
        &mut self,
        addon: &str,
        id: &str,
        choice: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = self.lib().addons.iter().find(|a| a.manifest.id == addon) else {
            return;
        };
        let Some(o) = m.manifest.options.iter().find(|o| o.id == id) else {
            return;
        };
        let focus = cx.focus_handle();
        let started = Instant::now();
        self.addons.capture = Some(Capture {
            profile: self.lib().profile.name.clone(),
            addon: addon.into(),
            id: id.into(),
            title: o.title().into(),
            previous: window.focused(cx),
            focus: focus.clone(),
            started,
            held: pad_buttons(),
            conflict: None,
            unsupported: false,
        });
        window.focus(&focus, cx);
        if let Some(value) = choice {
            self.assign_binding(value, window, cx);
            if self.addons.capture.is_none() {
                return;
            }
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(24)).await;
                let keep = this
                    .update_in(cx, |s, window, cx| {
                        let Some(c) = s.addons.capture.as_mut() else {
                            return false;
                        };
                        if c.started != started {
                            return false;
                        }
                        if !window.is_window_active() || started.elapsed() >= Duration::from_secs(10) {
                            s.close_binding(window, cx);
                            return false;
                        }
                        let held = pad_buttons();
                        let fresh = held & !std::mem::replace(&mut c.held, held);
                        if started.elapsed() >= Duration::from_millis(150)
                            && let Some(input) = pad_button(fresh)
                        {
                            if let Some((token, _)) = c.conflict.clone() {
                                match input {
                                    "pad.a" => s.assign_binding(&token, window, cx),
                                    "pad.b" => s.close_binding(window, cx),
                                    _ => {}
                                }
                            } else {
                                s.assign_binding(input, window, cx);
                            }
                        }
                        s.addons.capture.is_some()
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    fn close_binding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.addons.capture.take()
            && let Some(previous) = c.previous
        {
            window.focus(&previous, cx);
        }
        cx.notify();
    }

    fn assign_binding(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = &self.addons.capture else { return };
        let Some(m) = self
            .lib()
            .addons
            .iter()
            .find(|a| a.manifest.id == c.addon)
            .map(|a| a.manifest.clone())
        else {
            return self.close_binding(window, cx);
        };
        if self.lib().profile.name != c.profile || self.vanilla() {
            return self.close_binding(window, cx);
        }
        let value = serde_json::Value::from(token);
        let id = c.id.clone();
        if let Some(other) = self.lib().profile.binding_conflict(&m, &id, &value)
            && !c
                .conflict
                .as_ref()
                .is_some_and(|(v, label)| v == token && label == other.title())
        {
            let label = other.title().to_owned();
            if let Some(c) = self.addons.capture.as_mut() {
                c.conflict = Some((token.into(), label));
            }
            cx.notify();
            return;
        }
        self.close_binding(window, cx);
        self.update_profile(window, cx, |p| p.set_option(&m, &id, value).map(drop));
    }

    pub(crate) fn binding_layer(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.addons.capture.as_ref()?;
        let warning = c.conflict.clone();
        let message = if let Some((token, action)) = &warning {
            let key = keybind_states()
                .iter()
                .find(|s| s.value == token.as_str())
                .map(|s| s.text.as_str())
                .unwrap_or(token);
            trf!(
                "{key} is also assigned to {action}. Keep both assignments?",
                key = key,
                action = action
            )
        } else if c.unsupported {
            tr("Unsupported key. Try another input or use Pick.").to_owned()
        } else {
            tr("Press a key or controller button, click here or scroll. Esc cancels.").to_owned()
        };
        let listen = div()
            .w_full()
            .min_h(ctl(100.))
            .flex()
            .items_center()
            .text_size(font_px(16.))
            .child(message)
            .when(warning.is_none(), |d| {
                d.cursor_pointer()
                    .on_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let value = match ev.button {
                            MouseButton::Left => "mouse.left",
                            MouseButton::Middle => "mouse.middle",
                            MouseButton::Right => "mouse.right",
                            MouseButton::Navigate(NavigationDirection::Back) => "mouse.x1",
                            MouseButton::Navigate(NavigationDirection::Forward) => "mouse.x2",
                        };
                        this.assign_binding(value, window, cx);
                    }))
                    .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                        cx.stop_propagation();
                        let y = match ev.delta {
                            ScrollDelta::Pixels(p) => f32::from(p.y),
                            ScrollDelta::Lines(p) => p.y,
                        };
                        if y != 0. {
                            this.assign_binding(if y > 0. { "wheel.up" } else { "wheel.down" }, window, cx);
                        }
                    }))
            });
        let mut buttons = h_flex().gap(px(12.)).child(
            Button::new("bind-cancel")
                .outline()
                .tap_sm()
                .label(tr("Cancel"))
                .on_click(cx.listener(|this, _, window, cx| this.close_binding(window, cx))),
        );
        if let Some((value, _)) = warning {
            buttons = buttons.child(
                Button::new("bind-confirm")
                    .outline()
                    .tap_sm()
                    .label(tr("Keep both"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.assign_binding(&value, window, cx)),
                    ),
            );
        } else {
            buttons = buttons.child(
                Button::new("bind-clear")
                    .outline()
                    .tap_sm()
                    .label(tr("Clear"))
                    .on_click(cx.listener(|this, _, window, cx| this.assign_binding("none", window, cx))),
            );
        }
        Some(
            div()
                .id("bind-capture")
                .absolute()
                .inset_0()
                .occlude()
                .bg(hsla(0., 0., 0., 0.72))
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&c.focus)
                .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.is_held {
                        return;
                    }
                    let key = ev.keystroke.key.as_str();
                    if key == "escape" {
                        return this.close_binding(window, cx);
                    }
                    if let Some((token, _)) = this.addons.capture.as_ref().and_then(|c| c.conflict.clone()) {
                        if key == "enter" {
                            this.assign_binding(&token, window, cx);
                        }
                    } else if let Some(value) = keyboard(key) {
                        this.assign_binding(&value, window, cx);
                    } else if let Some(c) = this.addons.capture.as_mut() {
                        c.unsupported = true;
                        cx.notify();
                    }
                }))
                .child(
                    v_flex()
                        .w(px(500.))
                        .max_w_full()
                        .p(px(24.))
                        .gap(px(16.))
                        .bg(p.background)
                        .rounded(px(12.))
                        .child(heading(c.title.clone(), 22.))
                        .child(listen)
                        .child(muted(tr("Closes after 10 seconds."), p))
                        .child(buttons),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{keybind_states, keyboard, pad_button};
    #[test]
    fn capture_maps_to_the_same_tokens_as_the_manifest() {
        assert_eq!(keyboard("1").as_deref(), Some("key.49"));
        assert_eq!(keyboard("=").as_deref(), Some("key.187"));
        assert_eq!(keyboard("q").as_deref(), Some("key.81"));
        assert_eq!(keyboard("escape"), None);
        for i in 0..18 {
            if let Some(button) = pad_button(1 << i) {
                assert!(keybind_states().iter().any(|s| s.value == button));
            }
        }
    }
}
