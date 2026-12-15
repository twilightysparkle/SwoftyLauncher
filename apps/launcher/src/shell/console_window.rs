use crate::shell::notices::{Notification, Notify};
use gpui_kit::*;

use super::Shell;

impl Shell {
    pub(crate) fn restore_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.config().console {
            self.open_console(false, window, cx);
        }
    }

    pub(crate) fn set_console(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.console_opening {
            return;
        }
        if on {
            if self.console.is_none() {
                self.open_console(true, window, cx);
            }
        } else if let Some(handle) = self.console.take() {
            cx.defer(move |cx| {
                handle.update(cx, |_, window, _| window.remove_window()).ok();
            });
            self.save_console_preference(window, cx);
            cx.notify();
        }
    }

    fn open_console(&mut self, save_preference: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.console_opening = true;
        let opening = crate::features::console::open(self.store.clone(), cx.weak_entity(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = opening.await;
            this.update_in(cx, |this, window, cx| {
                this.console_opening = false;
                match result {
                    Ok((handle, _)) => {
                        this.console = Some(handle);
                        if save_preference {
                            this.save_console_preference(window, cx);
                        }
                    }
                    Err(error) => {
                        crate::app::app_log::action("open console").failed(&error);
                        window.notify(Notification::error(error.to_string()), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn save_console_preference(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.console = self.console.is_some();
        if let Err(error) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&error);
            window.notify(Notification::error(error.to_string()), cx);
        }
    }

    pub(super) fn console_closed(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self.console.is_some_and(|h| h.window_id() == id) {
            self.console = None;
            let mut config = self.store.config();
            config.console = false;
            self.store.save_config(&config).ok();
            cx.notify();
        }
    }
}
