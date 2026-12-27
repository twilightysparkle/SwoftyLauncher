use gpui_kit::{App, Entity, Render, Window, WindowOptions};

pub(crate) mod app_log;
pub(crate) mod chart_demo;
pub(crate) mod dialog_keys;
pub(crate) mod ending;
pub(crate) mod fonts;
pub(crate) mod one_launcher;
mod out_of_memory;
pub(crate) mod selection_demo;

/// Keep the asynchronous window request alive and quit when the primary window closes.
pub(crate) fn open_primary_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let opening = gpui_kit::open_window(options, cx, build);
    cx.spawn(async move |cx| {
        let (main, _) = match opening.await {
            Ok(window) => window,
            Err(error) => {
                app_log::action("open main window").failed(error);
                cx.update(|cx| cx.quit());
                return;
            }
        };
        app_log::step("window opened");
        cx.update(|cx| {
            cx.on_window_closed(move |cx, id| {
                if id == main.window_id() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
    })
    .detach();
}
