//! Keeps one launcher open per data folder: a second start brings the open one's window to the front and ends.

use std::sync::Mutex;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::data::paths::data_dir;
use swofty_core::platform::one_launcher::{OneLauncher, PATIENCE, Start};
use swofty_i18n::tr;

use super::app_log;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::{self, palette};

const LOOK_EVERY: Duration = Duration::from_millis(300);

static OPEN: Mutex<Option<OneLauncher>> = Mutex::new(None);

pub(crate) enum Taken {
    /// This is the launcher to open, with the reason when a second one can't be kept from opening.
    Open(Option<String>),
    /// Another launcher is open.
    Elsewhere,
}

pub(crate) fn take() -> Taken {
    let page = crate::shell::startup::asked_page();
    let_the_open_one_come_forward();
    let (one, why) = match OneLauncher::start(&data_dir(), page.as_deref(), PATIENCE) {
        Start::First(one) => (one, None),
        Start::Unguarded(one, why) => (one, Some(why)),
        Start::Shown => {
            eprintln!("Swofty Launcher is already open.");
            return Taken::Elsewhere;
        }
        Start::Silent => {
            eprintln!("Swofty Launcher is already open, but it isn't answering.");
            say_silent(finishing_a_move());
            return Taken::Elsewhere;
        }
    };
    with(|open| *open = Some(one));
    Taken::Open(why)
}

/// Windows lets only the program the player just started hand the front to another one.
fn let_the_open_one_come_forward() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // SAFETY: it takes a process id, or this constant for any process, and no pointers.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}

fn with<T>(f: impl FnOnce(&mut Option<OneLauncher>) -> T) -> T {
    f(&mut OPEN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A copy that takes over is about to be started: it has to wait for this one, not be answered by it.
pub(crate) fn pause() {
    with(|open| open.iter_mut().for_each(OneLauncher::pause));
}

/// The launcher only has to end now, after it left its room if it was in one: the next start waits for that.
pub(crate) fn closing() {
    with(|open| open.iter_mut().for_each(OneLauncher::close));
}

pub(crate) fn resume() {
    with(|open| open.iter_mut().for_each(OneLauncher::resume));
}

/// Lets the copy this launcher starts take over.
pub(crate) fn release() {
    with(|open| open.iter_mut().for_each(OneLauncher::release));
}

/// Goes on as the open launcher when that copy didn't start. False when another start took over in between, and this
/// one closes.
pub(crate) fn take_back(cx: &mut App) -> bool {
    let ours = with(|open| open.as_mut().is_none_or(OneLauncher::take_back));
    if !ours {
        app_log::note("another launcher opened in the meantime; closing");
        crate::features::multiplayer::closing::stay();
        cx.quit();
    }
    ours
}

/// Answers second starts from `window`: it comes to the front, and `open` gets the page one asks for. `open` says
/// whether it could take the page yet.
pub(crate) fn answer<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    open: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) -> bool + 'static,
) {
    cx.spawn_in(window, async move |this, cx| {
        let mut waiting: Option<String> = None;
        loop {
            cx.background_executor().timer(LOOK_EVERY).await;
            let asked = with(|one| one.as_ref().and_then(OneLauncher::asked));
            if asked.is_none() && waiting.is_none() {
                continue;
            }
            let shown = this.update_in(cx, |this, window, cx| {
                if let Some(page) = asked {
                    app_log::note("the launcher was started again: showing this window");
                    cx.activate(true);
                    window.activate_window();
                    if !page.is_empty() {
                        waiting = Some(page);
                    }
                }
                if waiting
                    .as_deref()
                    .is_some_and(|page| open(this, page, window, cx))
                {
                    waiting = None;
                }
            });
            if shown.is_err() {
                return;
            }
        }
    })
    .detach();
}

/// A launcher that starts finishes a move of the data folder before it has a window, which takes long for a big one.
fn finishing_a_move() -> bool {
    use swofty_core::data::{paths::platform_data_dir, relocate::journal_pending};
    journal_pending(&platform_data_dir())
}

/// A small window for a player whose open launcher doesn't answer, instead of nothing at all.
fn say_silent(moving: bool) {
    let config = swofty_core::store::Store::new(data_dir()).config();
    swofty_i18n::set_language(config.language.as_deref());
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            super::fonts::install(cx);
            gpui_kit::init(cx);
            theme::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(520.), px(260.)),
                    cx,
                ))),
                app_id: Some("net.swofty.ModLauncher".into()),
                titlebar: Some(TitlebarOptions {
                    title: Some(tr("Swofty Launcher").into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            super::open_primary_window(options, cx, move |_, cx| cx.new(|_| Silent { moving }));
        });
}

/// What the player can do about it on this system.
fn way_out(moving: bool, windows: bool) -> &'static str {
    if moving {
        tr("Leave it running: it opens by itself when it is done. With many addons this can take a while.")
    } else if windows {
        tr(
            "Close its window. If that doesn't work, end Swofty Launcher in Task Manager. Then start it again.",
        )
    } else {
        tr(
            "Close its window. If that doesn't work, end swofty-launcher in your system monitor. Then start it again.",
        )
    }
}

fn headline(moving: bool) -> &'static str {
    if moving {
        tr("Swofty Launcher is finishing the move of your addons and saves")
    } else {
        tr("Swofty Launcher is already open, but it isn't answering")
    }
}

struct Silent {
    moving: bool,
}

impl Render for Silent {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        v_flex()
            .size_full()
            .bg(p.background)
            .text_color(p.text)
            .child(TitleBar::new().bg(p.chrome))
            .child(
                v_flex()
                    .flex_1()
                    .p(px(28.))
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(font_px(18.))
                            .line_height(line_px(24.))
                            .child(headline(self.moving)),
                    )
                    .child(
                        div()
                            .text_size(font_px(14.))
                            .line_height(line_px(20.))
                            .text_color(p.text_muted)
                            .child(way_out(self.moving, cfg!(windows))),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex().justify_end().child(
                            Button::new("already-open-close")
                                .primary()
                                .h(px(36.))
                                .px(px(18.))
                                .label(tr("Close"))
                                .on_click(|_, _, cx| cx.quit()),
                        ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{headline, way_out};

    #[test]
    fn a_launcher_that_finishes_a_move_is_never_to_be_ended() {
        for windows in [true, false] {
            assert!(way_out(true, windows).starts_with("Leave it running"));
            assert!(way_out(false, windows).contains("end "));
        }
        assert!(headline(true).contains("the move") && headline(false).contains("isn't answering"));
    }
}
