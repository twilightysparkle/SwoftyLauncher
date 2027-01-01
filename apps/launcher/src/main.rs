#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod blocks;
mod dialogs;
mod features;
mod services;
mod shell;
mod ui;

use app::{app_log, chart_demo, dialog_keys, fonts};
use services::discord_presence::Presence;
use ui::theme;

use gpui_kit::component::{TitleBar, v_flex};
use gpui_kit::*;

fn main() {
    // The render service's webview process: no UI, no logs, nothing else of the launcher.
    #[cfg(windows)]
    {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        if args.first().is_some_and(|a| a == "render-host") {
            std::process::exit(swofty_render_host::main(&args[1..]));
        }
    }
    swofty_core::tls::install();
    if std::env::args().any(|a| a == "--selection-demo") {
        app::selection_demo::run();
        return;
    }
    if std::env::args().any(|a| a == "--chart-demo") {
        chart_demo::run();
        return;
    }
    let unguarded = match app::one_launcher::take() {
        app::one_launcher::Taken::Open(why) => why,
        app::one_launcher::Taken::Elsewhere => return,
    };
    swofty_core::data::relocate::recover_at_start();
    let data = swofty_core::data::paths::data_dir();
    if let Some(target) = swofty_core::data::relocate::dead::find(&data) {
        dialogs::dead_link::run(data, target);
        return;
    }
    app_log::start();
    if let Ok(line) = std::env::var(dialogs::dead_link::LOG_LINE) {
        app_log::note(&line);
    }
    if let Some(why) = unguarded {
        app_log::note(&format!("a second launcher can't be kept from opening: {why}"));
    }
    for line in swofty_core::data::relocate::take_log() {
        app_log::note(&line);
    }
    std::thread::spawn(|| match swofty_core::platform::links::register_current() {
        Ok(Some(done)) => app_log::note(&done),
        Ok(None) => {}
        Err(e) => app_log::note(&format!("couldn't register swofty:// links: {e}")),
    });
    app_log::step("starting the app runtime");
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    let prepared = app.background_executor().spawn(async { shell::Prepared::load() });
    let (presence, discord_worker) = Presence::start();
    let discord_presence = presence.clone();
    app_log::step("app runtime ready, entering the event loop");
    app.run(move |cx| {
        app_log::step("event loop running");
        features::multiplayer::closing::follow_the_system(cx);
        cx.spawn(async move |cx| {
            loop {
                app_log::beat();
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
        })
        .detach();
        fonts::install(cx);
        gpui_kit::init(cx);
        app_log::step("ui kit ready");
        theme::init(cx);
        dialog_keys::init(cx);
        ui::scroll::init(cx);
        app_log::step("theme ready, opening the window");
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.), px(900.)),
                cx,
            ))),
            window_min_size: Some(size(
                px(ui::scale::MIN_WINDOW_WIDTH),
                px(ui::scale::MIN_WINDOW_HEIGHT),
            )),
            app_id: Some("net.swofty.ModLauncher".into()),
            titlebar: Some(TitlebarOptions {
                title: Some(swofty_i18n::tr("Swofty Launcher").into()),
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };
        app::open_primary_window(options, cx, move |window, cx| {
            cx.new(|cx| Launcher::new(prepared, discord_presence, window, cx))
        });
    });
    app_log::note("closed");
    presence.shutdown(discord_worker);
    features::multiplayer::closing::finish();
}

struct Launcher {
    shell: Option<Entity<shell::Shell>>,
}

impl Launcher {
    fn new(
        prepared: Task<shell::Prepared>,
        discord_presence: Presence,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        app::one_launcher::answer(window, cx, |this, page, window, cx| {
            this.shell.as_ref().is_some_and(|shell| {
                shell.update(cx, |s, cx| {
                    let free = !s.data_move_locked();
                    if free {
                        s.open_asked(page, window, cx);
                    }
                    free
                })
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let prepared = prepared.await;
            app_log::step("store and library loaded");
            this.update_in(cx, |this, window, cx| {
                let shell = cx.new(|cx| shell::Shell::new(prepared, discord_presence, window, cx));
                shell.update(cx, |s, cx| {
                    s.restore_console(window, cx);
                    s.run_startup(window, cx);
                    s.show_data_move_result(window, cx);
                    s.scan_for_lost_data(window, cx);
                    s.start_ui_mode(window, cx);
                });
                this.shell = Some(shell);
                app_log::step("launcher shell built");
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self { shell: None }
    }
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        app_log::window_shown();
        if let Some(shell) = &self.shell {
            return shell.clone().into_any_element();
        }
        let p = theme::palette(cx);
        v_flex()
            .size_full()
            .bg(p.background)
            .text_color(p.text_muted)
            .child(TitleBar::new().bg(p.chrome))
            .child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(20.))
                    .child(ui::wordmark(220.))
                    .child(swofty_i18n::tr("Loading your launcher…")),
            )
            .into_any_element()
    }
}
