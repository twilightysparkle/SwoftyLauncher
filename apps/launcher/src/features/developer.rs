use crate::shell::Shell;
use crate::shell::notices::{Notification, Notify};
use gpui_kit::*;

impl Shell {
    pub(crate) fn set_developer(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut config = self.store.config();
        config.developer = on;
        if let Err(e) = self.store.save_config(&config) {
            crate::app::app_log::action("save settings").failed(&e);
            window.notify(Notification::error(e.to_string()), cx);
        }
        self.prefs.developer_mode = config.developer;
        cx.notify();
    }
}
