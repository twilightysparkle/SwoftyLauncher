use crate::dialogs::data_move::{check_old_copy, delete_old_copy};
use crate::dialogs::game_edited::Edited;
use crate::features::browser::Browser;
use crate::features::multiplayer::kept_line;
use crate::services::game::{self};
use crate::services::library::Library;
use crate::shell::notices::{Notification, Notify};
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use swofty_core::game::GameId;
use swofty_core::store::Store;

use super::account::Account;
use super::{Page, Seen, Shell};
use swofty_i18n::tr;

pub(crate) struct Prepared {
    store: Store,
    library: Library,
    news: crate::features::news::News,
    config: swofty_core::session::Config,
    seen: Seen,
}

impl Prepared {
    pub(crate) fn load() -> Self {
        crate::app::app_log::step("opening the store");
        swofty_core::store::set_warning_sink(crate::app::app_log::note);
        let store = Store::open_default().with_builtins(swofty_builtins::all());
        let migrated = store.migrate();
        crate::app::app_log::step("store migrated");
        swofty_core::online::server::usage::launcher_heartbeats(store.root.clone());
        let seen = Seen::read(&store);
        crate::app::app_log::step("loading the library");
        let mut library = Library::load(&store);
        crate::app::app_log::step("library loaded");
        match migrated {
            Ok(notes) => notes.iter().for_each(|n| {
                eprintln!("swofty-launcher: {n}");
                crate::app::app_log::note(n);
            }),
            Err(e) => library.error = Some(e.to_string()),
        }
        let config = store.config();
        let news = crate::features::news::News::load(&store.root);
        crate::app::app_log::step("settings and news read");
        Self {
            store,
            library,
            news,
            config,
            seen,
        }
    }
}

/// The subscriptions and background loops that live as long as the shell.
pub(crate) struct Background {
    _shaders_events: Subscription,
    _window_moved: Subscription,
    _console_closed: Subscription,
    _poll: Task<()>,
    _live: Task<()>,
    _updates: Task<()>,
    _catalog: Task<()>,
    _games: Task<()>,
    _lookups: Subscription,
}

impl Shell {
    /// Opens the page `page` names, as `--open=` and a second start of the launcher do.
    pub(crate) fn open_asked(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        match page {
            "saves" => self.open_page(Page::Careers, cx),
            "shaders" => self.open_page(Page::Shaders, cx),
            "addons" => self.open_page(Page::Addons, cx),
            "online" => {
                let page = self.tab_home(crate::shell::tabs::Tab::Multiplayer);
                self.open_page(page, cx);
            }
            "friends" => self.open_page(Page::Friends, cx),
            "login" => self.open_login_sheet(cx),
            "multiplayer" => self.open_page(Page::Multiplayer, cx),
            "coop" => self.open_page(Page::Coop, cx),
            "time-trial" | "timetrial" => self.open_page(Page::Online, cx),
            "browser" => self.open_page(Page::Browser, cx),
            "modpacks" => self.open_page(Page::Modpacks, cx),
            "setups" => self.open_page(Page::Setups, cx),
            "levels" => self.open_page(Page::Levels, cx),
            "db-editor" => self.open_page(Page::SaveEditor, cx),
            link if link == "account" || link.starts_with("settings") => {
                crate::features::settings::open_link(self, link, cx)
            }
            "donate" | "store" | "support" => self.open_page(Page::Store, cx),
            "moderation" => self.open_page(Page::Moderation, cx),
            "reports" => {
                self.open_page(Page::Moderation, cx);
                self.tt.view = crate::features::time_trial::View::Reports;
            }
            "profile" => self.open_profile_outside(None, cx),
            page if page.starts_with("join:") => {
                self.join_link(page.trim_start_matches("join:").to_owned(), window, cx);
            }
            page if page.starts_with("host:") => {
                self.room_host_again(page.trim_start_matches("host:").to_owned(), window, cx);
            }
            page if page.starts_with("profile:") => {
                self.open_profile_outside(Some(page.trim_start_matches("profile:").to_owned()), cx);
            }
            page if page.starts_with("addon:") => self.open_addon_link(&page["addon:".len()..], cx),
            page if page.starts_with("share:") => self.open_share(&page["share:".len()..], window, cx),
            page if page.starts_with("game-addon:") => {
                let rest = &page["game-addon:".len()..];
                if let Some((game, id)) = rest.split_once(':')
                    && let Some(game) = swofty_core::game::GameId::parse(game)
                {
                    let id = id.to_owned();
                    self.show_game_then(game, window, cx, move |s, _, cx| s.open_addon_link(&id, cx));
                }
            }
            page if page.starts_with("section:") => {
                let section = page.trim_start_matches("section:");
                if let Some(i) = self
                    .lib()
                    .sections
                    .iter()
                    .position(|s| format!("{}/{}", s.addon, s.spec.id) == section)
                {
                    self.open_page(Page::Section(i), cx);
                }
            }
            _ => {}
        }
    }

    pub fn new(
        prepared: Prepared,
        discord_presence: crate::services::discord_presence::Presence,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Prepared {
            store,
            library,
            news,
            config,
            seen,
        } = prepared;
        swofty_i18n::set_language(config.language.as_deref());
        super::prefs::apply_motion(config.reduce_motion, cx);
        crate::ui::theme::follow(config.appearance, window.appearance(), cx);
        cx.observe_window_appearance(window, |shell, window, cx| {
            let appearance = shell.store.config().appearance;
            if appearance == swofty_core::session::Appearance::System {
                crate::ui::theme::follow(appearance, window.appearance(), cx);
            }
        })
        .detach();
        let scaling = crate::shell::ui_mode::Scaling::new(&config, window, cx);
        let prefs = crate::shell::prefs::Prefs::from_config(&config);
        Self::guard_close(window, cx);
        Self::recover_in_background(&store, prefs.clear_old_session_logs, window, cx);
        Self::hint_onedrive(&store, window, cx);
        let poll = Self::poll_game(window, cx);
        Self::rediscover_periodically(cx);
        let live = Self::poll_live(cx);
        let updates = crate::features::update::Updates::watch(cx);
        let shell = cx.weak_entity();
        let console_closed = cx.on_window_closed(move |cx, id| {
            shell.update(cx, |s, cx| s.console_closed(id, cx)).ok();
        });
        crate::app::app_log::step("interface settings applied");
        let games = crate::shell::games::Games::new(&store.root, &config);
        crate::app::app_log::step("games read");
        let browser = Browser::new(&store.root, games.active, window, cx);
        let games_watch = Self::watch_games(cx);
        let shaders = cx.new(|cx| crate::features::shaders::ShadersView::new(store.clone(), window, cx));
        let shaders_events = cx.subscribe(&shaders, Self::shaders_event);
        let catalog = Browser::watch(cx);
        let mp = Self::start_account(&store, cx);
        Self::watch_multiplayer(window, cx);
        let root = store.root.clone();
        crate::app::app_log::step("pages and account ready");
        let mut ads = crate::features::ads::Ads::start(window, &root);
        if let Some(note) = ads.take_notice() {
            window.notify(note, cx);
        }
        let lookups = cx.observe_self(Self::look_for_unloadable);
        cx.observe_window_visibility(window, |shell, visibility, _, _| {
            shell.ads.window_visible(visibility.is_visible())
        })
        .detach();
        let window_moved = cx.observe_window_bounds(window, |this, _, _| this.ads.moved());
        let mut shell = Self {
            library,
            store,
            popup_timer: false,
            root_focus: cx.focus_handle(),
            online: crate::features::online::Online::new(&root),
            rooms: crate::features::multiplayer::Multiplayer::new(window, cx),
            manager: crate::features::multiplayer::ManagerRooms::new(window, cx),
            seen,
            sliders: HashMap::new(),
            requests: None,
            console: None,
            console_opening: false,
            consent_check: false,
            reload_generation: 0,
            slow_logged: false,
            updates: crate::features::update::Updates::started(),
            blocks: crate::blocks::Blocks::default(),
            painted: Instant::now(),
            low_memory: None,
            dock: crate::shell::download_dock::Dock::default(),
            addons: crate::features::addons::AddonsPage::new(window, cx),
            saves: crate::features::career_saves::SavesPage::default(),
            tt: crate::features::time_trial::TtPage::default(),
            store_page: crate::features::store::StorePage::default(),
            db: crate::features::db::Db::new(cx),
            news,
            news_scroll: Default::default(),
            browser,
            levels: crate::features::levels::Levels::new(window, cx),
            save_editor: crate::features::save_editor::SaveEditor::new(window, cx),
            modpacks: crate::features::modpacks::Modpacks::started(&root),
            shaders,
            tools: crate::features::tools::ToolsPage::new(&root),
            settings: crate::features::settings::Settings::new(window, cx),
            ads,
            game: crate::shell::probe::GameWatch::new(),
            launching: crate::shell::play::Launching::default(),
            account: crate::shell::account::Account {
                session: mp,
                busy: false,
                ban: None,
                toasts: Vec::new(),
                avatar: crate::services::avatar::load(&root),
                avatar_link: None,
                picture_busy: false,
                checks: Default::default(),
            },
            prefs,
            discord_presence,
            addon_views: crate::features::sections::AddonViews::default(),
            scaling,
            crashes: crate::dialogs::crash::Crashes::default(),
            layout: crate::shell::render::Layout {
                window_width: 1440.,
                content_width: 900.,
                page_height: crate::ui::scale::MIN_WINDOW_HEIGHT,
                short: false,
            },
            _background: crate::shell::startup::Background {
                _shaders_events: shaders_events,
                _window_moved: window_moved,
                _console_closed: console_closed,
                _poll: poll,
                _live: live,
                _updates: updates,
                _catalog: catalog,
                _games: games_watch,
                _lookups: lookups,
            },
            overlays: super::overlays::Overlays::default(),
            games,
            tours: crate::features::tour::Tours::new(&config, cx),
            design: crate::features::design_trial::DesignTrial::new(&config, cx),
            picker: Default::default(),
            social: crate::features::social::Social::new(window, cx),
            navigation: crate::shell::nav::Navigation {
                page: Page::News,
                cursor: None,
                popover: None,
                open_addon: None,
                highlight: None,
                transition: 0,
                profile_from: Page::News,
                profile_outside: false,
                notice_tab: Default::default(),
            },
        };
        crate::features::sections::AddonViews::refresh(&mut shell, cx);
        shell.follow_online_access(cx);
        shell.social_follow_account(cx);
        shell.update_discord_presence();
        shell.rediscover_games(cx);
        shell.settle_career_notice();
        shell.look_for_unloadable(cx);
        if let Some(page) = asked_page() {
            shell.open_asked(&page, window, cx);
        }
        shell.rooms.preview_dialog();
        if cfg!(debug_assertions) && std::env::var_os("SWOFTY_FAKE_NOTICES").is_some() {
            cx.update_global(|n: &mut crate::shell::notices::Notices, _| {
                let now = std::time::Instant::now();
                n.add(
                    Notification::success(swofty_i18n::tr("Updated Project Halo 0.1.2"))
                        .title(swofty_i18n::tr("Updated 1 of 1 addon"))
                        .action(swofty_i18n::tr("Turn on"), |_, _| {}),
                    now,
                );
                n.add(
                    Notification::warning(swofty_i18n::tr("Turning it off warns about your saves.")),
                    now,
                );
                n.add(
                    Notification::error(swofty_i18n::tr("Couldn't reach the addon registry."))
                        .title(swofty_i18n::tr("Download failed")),
                    now,
                );
            });
        }
        if cfg!(debug_assertions) && std::env::var_os("SWOFTY_FAKE_TOASTS").is_some() {
            use crate::shell::notices::{Toast, ToastKind, post_toast};
            use swofty_i18n::tr;
            let shown = std::time::Duration::from_secs(120);
            for toast in [
                Toast::new(ToastKind::FriendOnline, "Leo", tr("Is online")),
                Toast::new(
                    ToastKind::Comment,
                    "Kenji",
                    tr("Replied to your comment on F1 1990"),
                ),
                Toast::new(
                    ToastKind::FriendAccepted,
                    "Sam",
                    tr("Accepted your friend request"),
                ),
                Toast::new(
                    ToastKind::Message,
                    "Jordi",
                    "see you on track, bring the 1990 car",
                )
                .action(tr("Reply"), |_, _| {}),
                Toast::new(ToastKind::FriendRequest, "Mia", tr("Sent you a friend request"))
                    .action(tr("Accept"), |_, _| {})
                    .action(tr("Decline"), |_, _| {}),
                Toast::new(
                    ToastKind::RoomInvite,
                    "Ashton",
                    tr("Invited you to a race room \u{b7} 6/10"),
                )
                .action(tr("Join"), |_, _| {})
                .action(tr("Decline"), |_, _| {}),
            ] {
                post_toast(
                    Toast {
                        timeout: shown,
                        ..toast
                    },
                    cx,
                );
            }
        }
        crate::features::news::News::fetch(&mut shell, cx);
        shell.browser.sync_updates(&shell.library);
        Browser::fetch_catalog(&mut shell, cx);
        shell.db_profile_changed(cx);
        Self::warn_if_elevated(window, cx);
        // The window takes the shell with it when it closes, which can be before the app says that it quits.
        cx.on_release(|s, _| s.rooms_at_end()).detach();
        cx.on_app_quit(|s, _| {
            s.rooms_at_end();
            async {}
        })
        .detach();
        shell
    }

    fn guard_close(window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let confirming = Rc::new(std::cell::Cell::new(false));
        let writing = Rc::new(std::cell::Cell::new(false));
        window.on_window_should_close(cx, move |window, cx| {
            if shell.update(cx, |s, _| s.data_move_locked()).unwrap_or(false) {
                return false;
            }
            if shell.update(cx, |s, _| s.career_pending()).unwrap_or(false) {
                if !writing.replace(true) {
                    let handle = window.window_handle();
                    let writing = writing.clone();
                    let weak = shell.clone();
                    shell.update(cx, |s, cx| s.career_save(cx)).ok();
                    cx.spawn(async move |cx| {
                        let started = Instant::now();
                        while started.elapsed() < crate::features::save_editor::PATIENCE
                            && weak
                                .update(cx, |s, _| s.career_pending() && s.career_can_write())
                                .unwrap_or(false)
                        {
                            cx.background_executor()
                                .timer(crate::features::save_editor::POLL)
                                .await;
                        }
                        let downloads = weak.update(cx, |s, _| s.download_pending()).unwrap_or(0);
                        let playing = weak
                            .update(cx, |s, _| s.playing_in_room().is_some())
                            .unwrap_or(false);
                        if downloads == 0 && !playing {
                            handle.update(cx, |_, window, _| window.remove_window()).ok();
                        }
                        writing.set(false);
                    })
                    .detach();
                }
                return false;
            }
            let pending = shell.update(cx, |s, _| s.download_pending()).unwrap_or(0);
            let playing = shell.update(cx, |s, _| s.playing_in_room()).unwrap_or(None);
            if pending == 0 && playing.is_none() {
                return true;
            }
            if confirming.replace(true) {
                return false;
            }
            let downloads = tr("Exiting interrupts active downloads and discards queued jobs.");
            let (title, detail) = match playing {
                Some(room) if pending > 0 => (room.title(), format!("{} {downloads}", room.line())),
                Some(room) => (room.title(), room.line().to_owned()),
                None => (tr("Downloads are still in progress"), downloads.to_owned()),
            };
            let answer = window.prompt(
                PromptLevel::Warning,
                title,
                Some(&detail),
                &[tr("Keep launcher open"), tr("Exit anyway")],
                cx,
            );
            let handle = window.window_handle();
            let confirming = confirming.clone();
            let shell = shell.clone();
            cx.spawn(async move |cx| {
                if answer.await.ok() == Some(1) {
                    crate::app::app_log::note(&format!(
                        "closing with {pending} download(s) unfinished, playing in {playing:?}"
                    ));
                    shell.update(cx, |s, _| s.close_played_room()).ok();
                    handle.update(cx, |_, window, _| window.remove_window()).ok();
                }
                confirming.set(false);
            })
            .detach();
            false
        });
    }

    fn recover_in_background(
        store: &Store,
        clear_old_session_logs: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale = store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (old_copy, stuck) = cx
                .background_executor()
                .spawn(async move {
                    // Before anything below records or prunes saves, which would read as files missing from a move.
                    let old_copy = check_old_copy();
                    let stuck = restore_unfinished(&stale);
                    game::vault_at_start(&stale);
                    swofty_core::games::f1_manager_24::tracks::careers::remove_leftovers(&stale.root);
                    if clear_old_session_logs {
                        crate::features::settings::clear_logs_at_start(&stale.root);
                    }
                    (old_copy, stuck)
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                let Some((why, folder_moved)) = stuck else {
                    return;
                };
                // A Play pressed in the meantime restores the game folder itself.
                if s.launching.launch.is_none() && s.launching.game_edited.is_none() {
                    s.launching.game_edited = Some(Edited::Unfinished { why, folder_moved });
                    s.show_game_edited(window, cx);
                    cx.notify();
                }
            })
            .ok();
            // Last, since a large folder takes long to delete and nothing above has to wait for it.
            let left = cx
                .background_executor()
                .spawn(async move { delete_old_copy(old_copy) })
                .await;
            if let Some(left) = left {
                this.update_in(cx, |s, window, cx| s.say_old_copy_left(left, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn poll_game(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok((
                    store,
                    rediscover,
                    seen,
                    profile,
                    banner_due,
                    saves_open,
                    manager,
                    active,
                    low_memory,
                    dir,
                )) = this.update(cx, |s, _| {
                    let r = s.game.take_rediscover();
                    let profile = s.library.profile.name.clone();
                    let due = r || s.saves.banner_profile != profile || game::banner_stale();
                    (
                        s.store.clone(),
                        r,
                        s.requests,
                        profile,
                        due,
                        s.navigation.page == Page::Careers,
                        s.games.active == GameId::F1Manager24 || s.save_editor.open.is_some(),
                        s.games.active,
                        s.low_memory.clone(),
                        s.game.install.as_ref().map(|i| i.dir.clone()),
                    )
                })
                else {
                    break;
                };
                let (probe, low_memory) = cx
                    .background_executor()
                    .spawn(async move {
                        let probe = game::probe(
                            &store, rediscover, seen, &profile, banner_due, saves_open, manager,
                        )
                        .look_for_freeze(dir.as_deref());
                        let low_memory =
                            swofty_core::diagnostics::start_memory::now(active, low_memory.as_ref());
                        (probe, low_memory)
                    })
                    .await;
                if this
                    .update_in(cx, |s, window, cx| {
                        let kept = swofty_core::store::replaced::take_news(&s.store.root);
                        for kept in kept.chunk_by(|a, b| a.1.parent() == b.1.parent()) {
                            if let Some(line) = kept_line(kept) {
                                window.notify(Notification::info(line), cx);
                            }
                        }
                        s.recount_kept(cx);
                        let running = !probe.processes.is_empty() || probe.manager_running;
                        s.take_low_memory(low_memory, running, cx);
                        s.apply(probe, window, cx)
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(1000)).await;
            }
        })
    }

    fn rediscover_periodically(cx: &mut Context<Self>) {
        let rediscover = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(10)).await;
                if this.update(cx, |s, _| s.game.rediscover = true).is_err() {
                    break;
                }
            }
        });
        rediscover.detach();
    }

    fn poll_live(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                if this
                    .update(cx, |s, cx| {
                        crate::features::sections::AddonViews::live_poll(s, cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    fn start_account(
        store: &Store,
        cx: &mut Context<Self>,
    ) -> Option<swofty_core::online::server::sign_in::Session> {
        let mp = swofty_core::online::server::sign_in::load(&store.root);
        if let Some(current) = mp.clone() {
            let dir = store.root.clone();
            if current.allowed || current.coop {
                swofty_core::online::multiplayer::client::load_in_background(&dir, &current.token);
            }
            let token = current.token.clone();
            cx.spawn(async move |this, cx| {
                let refreshed = cx
                    .background_executor()
                    .spawn(
                        async move { swofty_core::online::server::sign_in::refresh_checked(&dir, &current) },
                    )
                    .await;
                this.update(cx, |s, cx| {
                    if let Some(current) = s.account.session.as_ref().filter(|s| s.token == token) {
                        Account::apply_check(s, refreshed, current.allowed, cx);
                    }
                })
                .ok();
                let data = this
                    .update(cx, |s, _| {
                        (s.store.clone(), s.game.install.as_ref().map(|i| i.dir.clone()))
                    })
                    .ok();
                if let Some((store, game)) = data {
                    cx.background_executor()
                        .spawn(async move {
                            swofty_core::online::timetrial::upload::flush(
                                &store.root,
                                game.as_deref(),
                                &store.config(),
                            );
                        })
                        .await;
                }
            })
            .detach();
        }
        Account::keep_checked(cx).detach();
        mp
    }

    /// Once for each game folder inside OneDrive, before it has caused any trouble.
    fn hint_onedrive(store: &Store, window: &mut Window, cx: &mut Context<Self>) {
        let store = store.clone();
        cx.spawn_in(window, async move |_, cx| {
            let due = cx
                .background_executor()
                .spawn(async move {
                    game::discover(&store).is_some_and(|install| {
                        swofty_core::platform::onedrive::hint_due(&store.root, &install.dir)
                    })
                })
                .await;
            if due {
                let note = Notification::warning(tr(
                    "OneDrive can lock the game's files and stop mods from being added or removed. Move F1 25 \
                     out of OneDrive, or quit OneDrive while you play.",
                ))
                .title(tr("F1 25 is inside OneDrive"))
                .autohide(false);
                cx.update(|window, cx| window.notify(note, cx)).ok();
            }
        })
        .detach();
    }

    fn warn_if_elevated(window: &mut Window, cx: &mut Context<Self>) {
        if cfg!(windows) {
            cx.spawn_in(window, async move |_, cx| {
                let elevated = cx
                    .background_executor()
                    .spawn(async { swofty_core::platform::run_as_admin::elevated() })
                    .await;
                if elevated {
                    let note = Notification::warning(
                        tr("Windows blocks dragging files onto a program that runs as administrator. Choose files \
                         with the launcher's buttons instead, or open Swofty Launcher normally to drag and drop."),
                    )
                    .title(tr("Running as administrator"));
                    cx.update(|window, cx| window.notify(note, cx)).ok();
                }
            })
            .detach();
        }
    }
}

/// The page this start asks to open: `SWOFTY_LAUNCHER_OPEN_PAGE`, else an `--open=<page>` argument (which
/// the copy restarted as administrator gets, to keep the room the player was in), else a `swofty://` link.
pub(crate) fn asked_page() -> Option<String> {
    if let Some(page) = std::env::var("SWOFTY_LAUNCHER_OPEN_PAGE")
        .ok()
        .filter(|p| !p.is_empty())
    {
        return Some(page);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // A link's start takes only the link's page: an `--open=` beside it came from the link's own text.
    if swofty_core::catalog::shares::has_link(&args) {
        return swofty_core::catalog::shares::link_arg(args);
    }
    swofty_core::platform::run_as_admin::open_arg(args)
}

/// Restores what an unfinished session left. When some of it stays: why, and whether its folder was moved.
fn restore_unfinished(store: &Store) -> Option<(String, bool)> {
    let note = |line: &str| crate::app::app_log::scrubbed(&format!("[restore] {line}"));
    match game::recover_stale(store) {
        Ok(done) => {
            if let Some(why) = done.skipped {
                note(&format!("an unfinished session was left as it is: {why}"));
            }
            done.lines.iter().for_each(|l| note(l));
            done.stuck
                .iter()
                .for_each(|l| note(&format!("not put back: {l}")));
            (!done.stuck.is_empty()).then(|| (done.stuck.join("\n"), done.folder_moved))
        }
        Err(e) => {
            note(&format!("could not restore after an unfinished session: {e}"));
            swofty_core::game_folder::recovery::session_left_open(&store.root).then_some((e, false))
        }
    }
}

#[cfg(test)]
mod start_order_tests {
    /// Saves pruned or recorded before the comparison would keep a moved folder's old copy for ever. The delete can be
    /// long, so the rest of a start doesn't wait for it.
    #[test]
    fn a_start_compares_a_moved_folders_old_copy_first_and_deletes_it_last() {
        let source = include_str!("startup.rs");
        let task = &source[source.find("fn recover_in_background(").unwrap()..];
        let at = |what: &str| {
            task.find(what)
                .unwrap_or_else(|| panic!("{what} is not in the task"))
        };
        let check = at("check_old_copy();");
        let delete = at("delete_old_copy(old_copy)");
        for other in ["restore_unfinished(&stale)", "game::vault_at_start(&stale)"] {
            assert!(check < at(other));
            assert!(at(other) < delete);
        }
        assert!(at("clear_logs_at_start") < delete);
    }
}
