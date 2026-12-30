use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::shell::notices::{Notification, Notify, post};
use crate::ui::Answers;
use crate::ui::scale::px;
use gpui_kit::component::WindowExt;
use gpui_kit::*;
use swofty_core::catalog;
use swofty_core::game_folder::reading::ReadWatch;
use swofty_core::online::multiplayer::client::{self as diag, Session, Setup, cant_host_again};
use swofty_core::online::multiplayer::edits::read_report;
use swofty_core::online::multiplayer::matching::{self, HostCompares, RoomCheck};
use swofty_core::online::multiplayer::types::{Career, RoomInfo};
use swofty_core::profile::CareerCalendar;
use swofty_i18n::{tr, trf};

use super::career::{Again, Pick, career_waits, coop_room_name, delete_question, delete_warning};
use super::career_set::{grow_seasons, grows};
use super::fix;
use super::model::*;
use super::room_game::Withdrawn;
use super::room_memory::others_wait;
use super::state::*;
use super::steward;
use super::tracker::{PlayWord, play_word};
use crate::shell::Launching;
use crate::shell::host::Host;
use crate::shell::host::PromptHost;
use crate::shell::tabs::room_home;
use crate::shell::{Page, Shell};
use crate::ui::monogram;
use crate::ui::theme::Palette;

/// Calls `tick` every [`TICK`] while the window is open. A timer drives it, not the drawing of the window, so it goes on
/// while another page shows and while the launcher is minimised.
pub(super) fn every_tick<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    tick: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor().timer(TICK).await;
            if this.update_in(cx, &tick).is_err() {
                break;
            }
        }
    })
    .detach();
}

impl Shell {
    pub(crate) fn watch_multiplayer(window: &mut Window, cx: &mut Context<Self>) {
        every_tick(window, cx, |shell, window, cx| {
            Multiplayer::tick(shell, window, cx);
            shell.follow_kept_room(window, cx);
            shell.follow_room(cx);
            shell.publish_tool_lobbies();
        });
    }

    pub(super) fn room_begin(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        if self.room_held() == RoomHeld::Over {
            self.room_change(start, window, cx);
            return;
        }
        if self.rooms.busy() || !Multiplayer::close_game(self, window, cx) {
            return;
        }
        self.rooms.notice = None;
        // The list may have got the player's own room while they were asked about the restart.
        let start = self.own_start(start);
        Multiplayer::start(self, start, cx);
        self.rooms.home = self.rooms.starting.is_some().then(|| self.asked_home());
    }

    /// Leaves the room that is over, whose page is still open, and opens the one `start` names once it is left. An
    /// F1 25 that still runs closes first: the player agreed to its restart. One they start while the room is being
    /// left is asked about again.
    fn room_change(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = self.room_game_pids();
        if !Multiplayer::close_game(self, window, cx) || !self.rooms.leave() {
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let since = Instant::now();
            loop {
                cx.background_executor().timer(TICK).await;
                let waits = this.update_in(cx, |s, window, cx| {
                    let unasked = game_unasked(&s.room_game_pids(), &agreed);
                    let step = change_step(s.room_held(), since.elapsed(), unasked);
                    match step {
                        ChangeStep::Wait => {}
                        ChangeStep::Open => s.room_begin(start.clone(), window, cx),
                        ChangeStep::Ask => s.room_ask_restart(start.clone(), window, cx),
                        ChangeStep::Late => {
                            crate::app::app_log::note(
                                "multiplayer: didn't open the next room, as the last one isn't left",
                            );
                            let why = tr("Your last room is still closing. Try again in a moment.");
                            window.notify(Notification::warning(why), cx);
                        }
                        ChangeStep::Drop => {}
                    }
                    step == ChangeStep::Wait
                });
                if !waits.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The F1 25 processes of the game's folder.
    fn room_game_pids(&self) -> Vec<u32> {
        let Some(install) = &self.game.install else {
            return Vec::new();
        };
        let games = self.game.processes.iter().filter(|g| g.is_in(&install.dir));
        games.map(|g| g.pid).collect()
    }

    fn own_start(&self, start: Start) -> Start {
        let me = self.account.session.as_ref().and_then(|s| s.id.as_deref());
        own_room(start, me, &self.rooms.lobby.rooms)
    }

    /// The Online page a room that is being opened is expected under, until the room says what it is: the one
    /// it was asked for on.
    fn asked_home(&self) -> Page {
        room_home(self.rooms.from_coop, self.nav_mp(), self.nav_coop())
    }

    /// Where the player's page stands once access to the rooms or to Co-op changed: a room they were looking at
    /// on a page that went with the access takes them to the page it lives under now.
    pub(crate) fn page_after_access(&self) -> Page {
        let access = (self.signed_in(), self.nav_mp());
        let room = (self.rooms.home, self.room_home());
        after_access_change(access, self.navigation.page, room, self.rooms.away)
    }

    /// Keeps the player on the room's page when what the room is settles after they asked for it: a co-op room
    /// joined by its code from the Multiplayer page opens under Co-op, and a race room the other way round.
    fn follow_room(&mut self, cx: &mut Context<Self>) {
        let home = self.room_home();
        if home.is_none() && self.rooms.starting.is_some() {
            // A room that is still being opened keeps the page it was asked for on.
            return;
        }
        let was = std::mem::replace(&mut self.rooms.home, home);
        if let Some(page) = followed(was, home, self.navigation.page, self.rooms.away) {
            self.open_page(page, cx);
        }
    }

    pub(super) fn room_play(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        self.room_open_start(start, false, window, cx);
    }

    /// Opens a room. An open F1 25 restarts for it, which the player is asked about unless they were `told`.
    pub(super) fn room_open_start(
        &mut self,
        start: Start,
        told: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.room_held().makes_way() {
            return;
        }
        let start = self.own_start(start);
        self.rooms.from_coop = self.navigation.page == Page::Coop;
        if self.rooms.demo && self.account.session.is_none() {
            self.rooms.home = Some(self.asked_home());
            self.rooms.demo_start(&start);
            cx.notify();
            return;
        }
        if let Some(install) = self.game.install.clone()
            && swofty_core::platform::run_as_admin::write_blocker(&install.dir).is_some()
        {
            let list = if self.rooms.from_coop {
                "coop"
            } else {
                "multiplayer"
            };
            let open = match &start {
                Start::Join(code) => format!("join:{code}"),
                Start::Return(code) => format!("host:{code}"),
                Start::Create(_) => list.to_owned(),
            };
            self.show_admin_needed(&install, Some(open), window, cx);
            return;
        }
        if told || !self.room_game_runs() {
            self.room_begin(start, window, cx);
            return;
        }
        self.room_ask_restart(start, window, cx);
    }

    /// Asks before an open F1 25 restarts for the room `start` names, and opens the room on a yes.
    fn room_ask_restart(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let ok = restart_ok_text(&start);
        // The dialog's builder runs on every frame it draws, so each run gets its own copy of the start.
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (shell, start) = (shell.clone(), start.clone());
            alert
                .title(tr("Restart F1 25?"))
                .description(tr(
                    "F1 25 is open, so it restarts for this room. Unsaved progress is lost.",
                ))
                .footer(Answers::new(ok))
                .on_ok(move |_, window, cx| {
                    shell
                        .update(cx, |s, cx| s.room_begin(start.clone(), window, cx))
                        .ok();
                    true
                })
        });
    }

    /// The play button while a shared session runs and F1 25 isn't building or running yet, so it can't be
    /// pressed as a second Play.
    pub(crate) fn room_play_word(&self) -> Option<PlayWord> {
        let m = &self.rooms;
        play_word(m.busy(), m.leaving, m.state.as_ref())
    }

    pub(crate) fn face(&self, name: &str, url: Option<&str>, size: f32, p: Palette) -> Div {
        match url.and_then(|u| self.rooms.faces.get(u)) {
            Some(image) => div()
                .size(px(size))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                .child(img(image.clone()).size_full()),
            None => monogram(name, size, p).rounded_full(),
        }
    }

    /// A picture fetched with [`Multiplayer::load_faces`], once it is in.
    pub(crate) fn fetched_image(&self, url: &str) -> Option<Arc<Image>> {
        self.rooms.faces.get(url).cloned()
    }

    pub(super) fn room_game_state(&self) -> GameState {
        let status = match &self.rooms.state {
            Some(state) if self.rooms.session.is_some() => state.game.as_ref(),
            _ => self.rooms.lobby.game.as_ref(),
        };
        GameState::of(!self.game.processes.is_empty(), status)
    }

    pub(super) fn room_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if create_check(self.rooms.public, self.rooms.check.as_ref()) != CreateCheck::Ready {
            return;
        }
        let typed = self.rooms.name.read(cx).value().trim().to_owned();
        let name = if typed.is_empty() {
            self.room_default_name()
        } else {
            typed
        };
        let settings = race_settings(name, self.rooms.public, self.rooms.max);
        self.room_play(Start::Create(settings), window, cx);
    }

    /// Opens the private room that plays `pick`: a saved career that no room has open, or for a new one the
    /// popup that picks its kind first. A Progressive career gets the season addons for the season it plays now
    /// and the next one into its set first, so the room hands both players them.
    pub(super) fn coop_start(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if pick == Pick::New {
            self.career_new_open(cx);
            return;
        }
        if self.rooms.careers.preparing.is_some() {
            return;
        }
        let name = coop_room_name(self.account.display_name().as_deref());
        let growing = match &pick {
            Pick::Saved(id) => self.rooms.careers.find(id).filter(|c| grows(c)).cloned(),
            Pick::New => None,
        };
        let (Some(career), Some(token)) = (growing, self.room_token()) else {
            if let Some(settings) = self.rooms.careers.settings(name, &pick) {
                self.room_play(Start::Create(settings), window, cx);
            }
            return;
        };
        self.rooms.load_again();
        self.rooms.careers.preparing = Some(career.career_id.clone());
        cx.notify();
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            let grown = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&store.root, Some(&token)).map_err(|e| module_why(&e))?;
                    grow_seasons(&store, &token, &career)
                })
                .await;
            this.update_in(cx, |s, window, cx| {
                s.rooms.careers.preparing = None;
                if let Err(why) = grown {
                    diag::line(format!(
                        "launcher: couldn't add the career's season addons: {why}"
                    ));
                }
                if let Some(settings) = s.rooms.careers.settings(name, &pick) {
                    s.room_play(Start::Create(settings), window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn room_default_name(&self) -> String {
        default_room_name(self.account.session.as_ref().map(|m| m.name.as_str()))
    }

    pub(super) fn room_open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rooms.busy() {
            return;
        }
        self.rooms.dialog = Some(RoomDialog::Create);
        self.ask_room_software();
        self.rooms.error = None;
        if self.rooms.name.read(cx).value().is_empty() {
            let name = self.room_default_name();
            self.rooms.name.update(cx, |s, cx| s.set_value(name, window, cx));
        }
        window.focus(&self.rooms.name.focus_handle(cx), cx);
        self.room_check_unlisted(cx);
        cx.notify();
    }

    /// Opens another room for the career of the room that is over. An F1 25 that still runs is asked about first.
    pub(super) fn room_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let again = self
            .rooms
            .state
            .as_ref()
            .and_then(|s| self.rooms.careers.again(s));
        match again {
            Some(Again::Continue(id)) => self.coop_start(Pick::Saved(id), window, cx),
            Some(Again::Start(settings)) => self.room_play(Start::Create(settings), window, cx),
            None => {}
        }
    }

    /// Asks before deleting the saved career with `id`, which takes its save from both players.
    pub(super) fn room_delete_career(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let careers = &self.rooms.careers;
        let Some(career) = careers.find(&id) else {
            return;
        };
        let shell = cx.entity().downgrade();
        let delete = move |cx: &mut App| {
            let id = id.clone();
            shell
                .update(cx, |s, cx| Multiplayer::delete_career(s, id, cx))
                .ok();
        };
        ask_to_delete(career, delete, window, cx);
    }

    /// Reads which addons on in this profile a room can't use, off the UI thread, for the create popup.
    fn room_check_unlisted(&mut self, cx: &mut Context<Self>) {
        let previewed = std::env::var(super::preview::UNLISTED_ENV).ok();
        if let Some(names) = super::preview::unlisted(cfg!(debug_assertions), previewed.as_deref()) {
            self.rooms.check = Some(RoomCheck {
                unlisted: names,
                barred: Vec::new(),
                listing: true,
            });
            return;
        }
        self.rooms.check = None;
        let (store, profile) = (self.store.clone(), self.library.profile.name.clone());
        cx.spawn(async move |this, cx| {
            let check = cx
                .background_executor()
                .spawn(async move {
                    matching::room_check(&store, &profile, || matching::listing_for_installed(&store))
                })
                .await
                .unwrap_or_else(|e| {
                    eprintln!("swofty-launcher: couldn't check this profile's addons for a room: {e}");
                    RoomCheck {
                        listing: true,
                        ..RoomCheck::default()
                    }
                });
            this.update(cx, |s, cx| {
                s.rooms.check = Some(check);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn room_open_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rooms.busy() {
            return;
        }
        self.rooms.dialog = Some(RoomDialog::Code);
        self.ask_room_software();
        self.rooms.error = None;
        window.focus(&self.rooms.code.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn room_close_dialog(&mut self, cx: &mut Context<Self>) {
        if self.games.active == swofty_core::game::GameId::F1Manager24 {
            self.manager_close_dialog(cx);
        }
        if self.rooms.dialog.as_ref().is_some_and(RoomDialog::opens_a_room) {
            self.rooms.cancel_start();
        }
        self.rooms.dialog = None;
        self.rooms.error = None;
        cx.notify();
    }

    /// Shows or hides a room's addons under its row in the list.
    pub(super) fn room_toggle_addons(&mut self, code: String, cx: &mut Context<Self>) {
        self.rooms.expanded = if self.rooms.expanded.as_deref() == Some(code.as_str()) {
            None
        } else {
            Some(code)
        };
        self.rooms.addons_scroll = ScrollHandle::new();
        cx.notify();
    }

    pub(super) fn room_join_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.rooms.code.read(cx).value().trim().to_owned();
        if !code.is_empty() {
            self.room_play(Start::Join(code), window, cx);
        }
    }

    /// Joins the room with `code` the way typing the code does, as an invite or a friend's room asks. The room this
    /// launcher is in shows its page instead, and with any other room open or on its way a line says so. A room that
    /// is over is left for it.
    pub(crate) fn room_join_by_code(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.room_join_answer(&code) {
            JoinAnswer::Joins => self.room_play(Start::Join(code), window, cx),
            JoinAnswer::Shows => self.room_step_in(cx),
            JoinAnswer::Says(why) => {
                crate::app::app_log::note(
                    "multiplayer: didn't join a room, as this launcher has one already",
                );
                window.notify(Notification::info(why), cx);
            }
        }
    }

    /// Whether this launcher is in an F1 25 room or opening one, so that joining another opens no page.
    pub(crate) fn room_taken(&self) -> bool {
        !self.room_held().makes_way()
    }

    fn room_held(&self) -> RoomHeld {
        let m = &self.rooms;
        room_held(m.busy(), m.leaving, m.starting.is_some(), m.state.as_ref())
    }

    fn room_join_answer(&self, code: &str) -> JoinAnswer {
        join_answer(self.rooms.is_own_room(code), self.room_held())
    }

    /// Takes a host whose launcher started again back into their room.
    pub(crate) fn room_host_again(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        super::kept_room::answered();
        self.open_page(Page::Multiplayer, cx);
        self.room_play(Start::Return(code), window, cx);
    }

    pub(crate) fn room_leave(&mut self, cx: &mut Context<Self>) {
        if Multiplayer::leave_and_close(self, cx) {
            cx.notify();
        }
    }

    /// The room's start that waits on the memory warning goes on at once.
    pub(super) fn room_start_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        diag::line("launch: the player chose Start anyway");
        self.rooms.game.memory.go();
        Multiplayer::launch(self, window, cx);
        cx.notify();
    }

    pub(super) fn room_retry(&mut self, cx: &mut Context<Self>) {
        if self.rooms.session.is_none() && self.rooms.demo && self.rooms.preview.is_some() {
            self.rooms.demo_retry();
            cx.notify();
            return;
        }
        if self.rooms.fix.retry() {
            cx.notify();
            return;
        }
        if let Some(session) = &self.rooms.session {
            session.retry();
        }
        cx.notify();
    }

    /// Opens the join popup for the open room with `code`.
    pub(super) fn room_open(&mut self, code: String, cx: &mut Context<Self>) {
        self.rooms.dialog = Some(RoomDialog::Join(code));
        self.ask_room_software();
        self.rooms.error = None;
        self.rooms.dialog_scroll = ScrollHandle::new();
        cx.notify();
    }

    /// Back to the list of rooms from the room page: the room keeps running.
    pub(crate) fn room_step_out(&mut self, cx: &mut Context<Self>) {
        if self.rooms.focus() == RoomFocus::InRoom {
            self.rooms.away = true;
            cx.notify();
        }
    }

    /// Opens the room's page, on the Online page it lives under.
    pub(crate) fn room_step_in(&mut self, cx: &mut Context<Self>) {
        self.rooms.away = false;
        self.open_page(self.room_home().unwrap_or(Page::Multiplayer), cx);
    }

    pub(super) fn room_copy_code(&mut self, code: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        self.rooms.copied = Some(Instant::now());
        cx.notify();
    }

    /// Shows the player the game's own menus while the room's game starts under its cover.
    pub(super) fn room_show_game(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = &self.rooms.session {
            match diag::show_game(session.game_dir()) {
                Ok(()) => crate::app::app_log::note("multiplayer: asked f1 25 to show its menus"),
                Err(e) => crate::app::app_log::action("show f1 25").failed(&e),
            }
        }
        cx.notify();
    }
}

impl Multiplayer {
    pub(super) fn load_shown_faces<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let m = host.split().0;
        let members = m
            .state
            .iter()
            .flat_map(|s| &s.members)
            .filter_map(|x| x.avatar.as_ref());
        let hosts = m.lobby.rooms.iter().filter_map(|r| r.host.avatar.as_ref());
        let players = m
            .lobby
            .rooms
            .iter()
            .flat_map(|r| &r.players)
            .filter_map(|x| x.avatar.as_ref());
        let partners = m
            .careers
            .list
            .iter()
            .flat_map(|c| &c.members)
            .filter_map(|x| x.avatar.as_ref());
        let wanted: Vec<String> = members
            .chain(hosts)
            .chain(players)
            .chain(partners)
            .cloned()
            .collect();
        Self::load_faces(host, wanted, cx);
    }

    pub(crate) fn load_faces<H: Host<Self>>(host: &mut H, urls: Vec<String>, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let wanted = unasked(urls, &m.faces_asked);
        if wanted.is_empty() {
            return;
        }
        m.faces_asked.extend(wanted.iter().cloned());
        let dir = needs.store.root.join(catalog::CACHE_DIR).join(AVATARS_DIR);
        cx.spawn(async move |this, cx| {
            let faces: Vec<(String, Arc<Image>)> = cx
                .background_executor()
                .spawn(async move {
                    wanted
                        .into_iter()
                        .filter_map(|url| crate::features::news::image(&dir, &url).map(|i| (url, i)))
                        .collect()
                })
                .await;
            this.update(cx, |host, cx| {
                host.split().0.faces.extend(faces);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn poll_game<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(dir) = needs.game_dir.map(Path::to_path_buf) else {
            m.lobby.no_game(Instant::now());
            return;
        };
        let running = needs.running;
        m.lobby.game_polling = true;
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { read_game(&dir, running) })
                .await;
            this.update(cx, |host, cx| {
                if host.split().0.lobby.took_game(status, Instant::now()) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn poll_rooms<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(token) = needs.token.map(str::to_owned) else {
            return;
        };
        m.lobby.rooms_polling = true;
        let data = needs.store.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| module_why(&e))?;
                    diag::rooms(&token)
                })
                .await;
            this.update(cx, |host, cx| {
                host.split().0.lobby.took_rooms(result, Instant::now());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the player's saved careers off the UI thread. A session module or a room server from before career
    /// rooms answers with an error, and the Co-op page then offers no career room. The answer is taken only
    /// while the account that asked is still the one signed in.
    pub(super) fn poll_careers<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(token) = needs.token.map(str::to_owned) else {
            return;
        };
        m.careers.belongs_to(Some(&token));
        m.careers.polling = true;
        let asked = token.clone();
        let data = needs.store.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| module_why(&e))?;
                    diag::careers(&token)
                })
                .await;
            this.update(cx, |host, cx| {
                let careers = &mut host.split().0.careers;
                if careers.is_for(&asked) {
                    careers.took(result, Instant::now());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Deletes the saved career with `id` off the UI thread. The room server refuses anyone but the player who
    /// started it, and the page shows why, while the account that asked is still the one signed in.
    pub(super) fn delete_career<H: Host<Self>>(host: &mut H, id: String, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(token) = needs.token.map(str::to_owned) else {
            // A debug build's preview has no room server to ask.
            if m.demo {
                m.careers.deleted(&id, Ok(()));
                cx.notify();
            }
            return;
        };
        if !m.careers.begin_delete(&id) {
            return;
        }
        let owner = token.clone();
        let data = needs.store.root.clone();
        cx.spawn(async move |this, cx| {
            let asked = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&data, Some(&token)).map_err(|e| module_why(&e))?;
                    diag::delete_career(&token, &asked)
                })
                .await;
            this.update(cx, |host, cx| {
                let careers = &mut host.split().0.careers;
                if careers.is_for(&owner) {
                    careers.deleted(&id, result);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn read_print<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(dir) = needs.game_dir.map(Path::to_path_buf) else {
            return;
        };
        let (store, profile) = (needs.store.clone(), needs.profile.to_owned());
        m.lobby.print_busy = true;
        cx.spawn(async move |this, cx| {
            let print = cx
                .background_executor()
                .spawn(async move { read_own(&store, &profile, &dir) })
                .await;
            this.update(cx, |host, cx| {
                host.split().0.lobby.took_print(print);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens or joins a room off the UI thread with this profile's addons.
    pub(super) fn start<H: Host<Self>>(host: &mut H, start: Start, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        if m.busy() {
            return;
        }
        let Some(token) = needs.token.map(str::to_owned) else {
            return;
        };
        let Some(dir) = needs.game_dir.map(Path::to_path_buf) else {
            m.error = Some(tr("F1 25 was not found. Locate it from the play bar first.").into());
            cx.notify();
            return;
        };
        let (store, profile) = (needs.store.clone(), needs.profile.to_owned());
        let listed = match &start {
            Start::Join(code) => m
                .lobby
                .rooms
                .iter()
                .find(|r| r.code == *code)
                .and_then(|r| r.addons.as_ref())
                .and_then(matching::listed_addons),
            Start::Create(_) | Start::Return(_) => None,
        };
        m.load_again();
        m.starting = Some(starting(&start));
        m.error = None;
        m.careers.asks(match &start {
            Start::Create(settings) => Some(settings),
            Start::Join(_) | Start::Return(_) => None,
        });
        let returns = matches!(start, Start::Return(_));
        // Going back to a room doesn't say yet which it is. A public one was created without such an addon.
        let compares = match &start {
            Start::Create(settings) => settings.takes_any_addon(),
            Start::Return(_) => true,
            Start::Join(_) => false,
        }
        .then(HostCompares::default);
        let played = Played::default();
        m.played = played.clone();
        let (watch, rereads) = (ReadWatch::default(), ReadWatch::default());
        m.reading = watch.clone();
        m.read_shown = None;
        m.rereading = rereads.clone();
        let opening = watch.clone();
        let account = swofty_core::tools::online::binding(&token);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    diag::load(&store.root, Some(&token)).map_err(|e| module_why(&e))?;
                    let joining = matches!(start, Start::Join(_));
                    let (read, roomed) = match (&listed, joining) {
                        (Some(addons), true) => (room_local(&store, &profile, &dir, addons, &watch), true),
                        _ if starts_on_room_profile(&profile, &start) => {
                            (vanilla_local(&store, &dir, &watch), true)
                        }
                        (_, false) => match &compares {
                            Some(compares) => {
                                let listing =
                                    |root: &Path| catalog::cached(root).or_else(|| catalog::fetch(root).ok());
                                (
                                    read_host(&store, &profile, &dir, compares, listing, &watch),
                                    false,
                                )
                            }
                            None => (read_local(&store, &profile, &dir, &watch), false),
                        },
                        (None, true) => join_local(&store, &profile, &dir, &watch),
                    };
                    watch.pass().map_err(|e| e.to_string())?;
                    let local = read
                        .inspect_err(|e| {
                            diag::line(format!("session not started: couldn't read the addons: {e}"));
                        })
                        .map_err(|e| trf!("Couldn't read your addons: {e}", e = e).to_string())?;
                    let mut setup = Setup::new(&token, &dir, local);
                    setup.room_launch = true;
                    if roomed {
                        played.room();
                    }
                    let (refresh_store, refresh_profile, refresh_dir) =
                        (store.clone(), profile.clone(), dir.clone());
                    setup.refresh = Some(Arc::new(move || {
                        let own = played.built().is_none();
                        match compares.as_ref().filter(|_| own) {
                            Some(compares) => read_host(
                                &refresh_store,
                                &refresh_profile,
                                &refresh_dir,
                                compares,
                                catalog::cached,
                                &rereads,
                            ),
                            None => read_local(
                                &refresh_store,
                                played.profile(&refresh_profile),
                                &refresh_dir,
                                &rereads,
                            ),
                        }
                        .ok()
                    }));
                    match start {
                        Start::Create(settings) => Session::create(setup, &settings),
                        Start::Join(code) => Session::join(setup, &code),
                        Start::Return(code) => Session::host_again(setup, &code),
                    }
                })
                .await;
            this.update(cx, |host, cx| {
                if opening.stopped() {
                    diag::line("launcher: the room wasn't opened: cancelled while the addons were read");
                    return;
                }
                let m = host.split().0;
                m.starting = None;
                m.read_shown = None;
                match result {
                    Ok(session) => {
                        let state = session.state();
                        m.careers.saw(&state);
                        m.state = Some(state);
                        m.session = Some(session);
                        m.returning = returns.then(Instant::now);
                        m.session_account = Some(account);
                        m.dialog = None;
                        m.away = false;
                    }
                    // A room its host can't go back to closes on the server.
                    Err(e) if cant_host_again(&e) => m.room_is_gone(),
                    Err(e) => m.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The online page's tick: the room's launch and game watch, leaving, and the page's polls while it
    /// shows.
    pub(super) fn tick<H: Host<Self> + PromptHost<Launching>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        Self::withdraw(host, window, cx);
        let (m, needs) = <H as Host<Self>>::split(host);
        let short = m.session.is_some() && needs.short_of_memory;
        m.game.memory.follow(short, Instant::now());
        Self::launch(host, window, cx);
        Self::match_host(host, cx);
        // The game going back to the main menu after a room is a leave: close it, so the player can't carry the
        // room's borrowed ids into Career. The game's status is polled here too, so this holds even while the
        // launcher isn't on the Multiplayer page as the game runs.
        let (quit_to_menu, poll_session_game) = {
            let (m, needs) = <H as Host<Self>>::split(host);
            (
                m.session.is_some()
                    && needs.running
                    && m.game.closing.is_none()
                    && !m.leaving
                    && m.game.left_to_menu(m.lobby.game.as_ref()),
                m.session.is_some() && m.lobby.game_due(Instant::now()),
            )
        };
        if quit_to_menu {
            Self::leave_and_close(host, cx);
        }
        if poll_session_game {
            Self::poll_game(host, cx);
        }
        let dialog = window.has_active_dialog(cx);
        let (m, needs) = <H as Host<Self>>::split(host);
        let mut changed = !dialog && m.drop_held();
        if let Some(plugin) = m.game.read_plugin(&needs.store.root) {
            diag::line(format!("launcher: {plugin}"));
            changed = true;
        }
        changed |= m.watch_game(
            needs.running,
            needs.busy,
            || session_ended(needs.store),
            Instant::now(),
        );
        changed |= m.end_return(Instant::now());
        if m.leaving && m.session.as_ref().is_none_or(Session::is_finished) {
            m.finish_leaving();
            changed = true;
        }
        if !needs.shown {
            m.visible = false;
            if changed {
                cx.notify();
            }
            return;
        }
        let now = Instant::now();
        let read = m.starting.as_ref().and_then(|_| m.reading.now());
        changed |= std::mem::replace(&mut m.read_shown, read) != read;
        if !m.visible {
            m.visible = true;
            m.lobby.refresh();
            m.careers.refresh();
            if let Some(token) = needs.token {
                diag::NEWER.ask_now(token);
            }
        }
        changed |= swofty_core::online::modules::progress(diag::MODULE).is_some();
        let failed = diag::unavailable();
        let refused = refusal(
            m.refused.clone(),
            diag::is_loaded(),
            failed.as_ref().map(module_why),
        );
        if refused != m.refused {
            match &refused {
                Some(why) => crate::app::app_log::note(&format!(
                    "multiplayer: not available: {}",
                    failed.as_ref().map_or(why.as_str(), |f| f.why.as_str())
                )),
                None => m.lobby.rooms_at = None,
            }
            m.refused = refused;
            changed = true;
        }
        if let Some(session) = &m.session {
            let mut state = session.state();
            fix::hide_career_host_mismatch(&mut state);
            if let Some(fix) = m.fix.view() {
                fix::patch(&mut state, &fix);
            }
            fix::hide_unbuilt_mismatch(&mut state);
            fix::note_other_copies(&mut state);
            fix::note_unsure(&mut state, &m.fix.unsure);
            fix::note_left_off(&mut state, &m.fix.left_off);
            if m.state.as_ref() != Some(&state) {
                m.careers.saw(&state);
                m.state = Some(state);
                changed = true;
            }
        }
        changed |= m.back_to_careers();
        changed |= m
            .state
            .as_ref()
            .is_some_and(|s| career_waits(s, crate::services::game::now_secs() as u64));
        if let Some(token) = needs.token {
            diag::NEWER.ask(token);
        }
        let newer = diag::NEWER.newer();
        changed |= std::mem::replace(&mut m.newer_module, newer) != newer;
        if m.copied
            .is_some_and(|at| now.duration_since(at) > Duration::from_secs(2))
        {
            m.copied = None;
            changed = true;
        }
        let offered = m.steward_offered(needs.running);
        if !offered {
            changed |= m.steward.forget();
        }
        if changed {
            cx.notify();
        }
        if offered && m.steward.due(now) {
            Self::read_steward(host, cx);
        }
        let m = <H as Host<Self>>::split(host).0;
        if m.session.is_none() && m.lobby.game_due(now) {
            Self::poll_game(host, cx);
        }
        let (m, needs) = <H as Host<Self>>::split(host);
        // The room list shows under the room strip while a room is joined too, so it keeps refreshing.
        if needs.rooms && m.lobby.rooms_due(now, m.in_room()) {
            Self::poll_rooms(host, cx);
        }
        // Only an account with Co-op access asks for its careers: the room server refuses anyone else.
        let (m, needs) = <H as Host<Self>>::split(host);
        if needs.coop && m.careers.due(now) {
            Self::poll_careers(host, cx);
        }
        let m = <H as Host<Self>>::split(host).0;
        if m.session.is_none() && m.lobby.print_due() {
            Self::read_print(host, cx);
        }
        Self::load_shown_faces(host, cx);
    }

    /// Matches what the room's game is built for once the session has it ([`fix::target`]): for a joiner the
    /// host's addons, and for every player of a career with a set the career's addons. Installs from the Addon
    /// Browser (and the career rooms' list), then the room or career profile, off the UI thread. The room
    /// launch waits for it ([`super::fix::RoomFix::holds`]).
    pub(super) fn match_host<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(session) = &m.session else {
            return;
        };
        m.host_print = session.host_print();
        let launched = m.game.launching || needs.running;
        let target = fix::target(Some(&session.state()), m.host_print.as_ref());
        let key = target.as_ref().map(fix::Target::key);
        if !m.fix.due(key.as_deref(), launched) {
            return;
        }
        let (Some(target), Some(key), Some(dir)) = (target, key, needs.game_dir.map(Path::to_path_buf))
        else {
            return;
        };
        let job = fix::MatchJob::new(&m.fix.begin(&key));
        let watch = m.fix.watch.clone();
        let read = watch.clone();
        let career = matches!(target, fix::Target::Career { .. });
        match &target {
            fix::Target::Host(print) => diag::line(format!(
                "launcher: matching the host's {} addon(s) for the room",
                print.addons.len()
            )),
            fix::Target::Career { set, left_out, .. } => diag::line(format!(
                "launcher: building the career's {} addon(s) (set {}), {} left out",
                set.addons.len(),
                set.rev,
                left_out.len()
            )),
        }
        let (store, profile) = (needs.store.clone(), needs.profile.to_owned());
        let token = needs.token.map(str::to_owned);
        let room = session.state().room;
        let career_room = room.as_ref().is_some_and(RoomInfo::is_career);
        let career_id = room.and_then(|r| r.career_id);
        cx.spawn(async move |this, cx| {
            let worker = job.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    match &target {
                        fix::Target::Host(print) => {
                            fix::run(&store, &profile, &dir, print, career_room, &worker, &read)
                        }
                        fix::Target::Career { set, left_out, host } => {
                            let room_addons = token
                                .as_deref()
                                .map(|t| {
                                    diag::room_addons(t)
                                        .inspect_err(|e| {
                                            diag::line(format!(
                                                "launcher: couldn't read the career rooms' addons: {e}"
                                            ));
                                        })
                                        .unwrap_or_default()
                                })
                                .unwrap_or_default();
                            // A career the game hasn't made yet has no changes to its calendar.
                            let calendar = match (&token, &career_id) {
                                (Some(token), Some(id)) => {
                                    let report = read_report(&store.root, &dir, id);
                                    fix::read_calendar(
                                        || diag::career_edits(token, id).map(|e| e.calendar(report.as_ref())),
                                        std::thread::sleep,
                                    )
                                }
                                _ => Ok(CareerCalendar::default()),
                            };
                            fix::run_career(
                                &store,
                                &profile,
                                &dir,
                                set,
                                left_out,
                                *host,
                                room_addons,
                                calendar,
                                &worker,
                                &read,
                            )
                        }
                    }
                })
                .await;
            this.update(cx, |host, cx| {
                let kept = job.take_kept();
                if let Some(line) = fix::kept_line(&kept) {
                    diag::line(format!("launcher: kept {} replaced addon(s)", kept.len()));
                    post(Notification::info(line), cx);
                }
                let m = host.split().0;
                if !m.fix.owns(&job) || watch.stopped() {
                    diag::line("launcher: discarded the addon match of a room that was left");
                    return;
                }
                let result = match result {
                    Ok(fix::Built {
                        local,
                        lines,
                        left_off,
                        unsure,
                        stopped,
                    }) => {
                        m.fix.left_off = left_off;
                        m.fix.unsure = unsure;
                        if career {
                            diag::line("launcher: the career profile has the career's addons");
                            m.played.career();
                        } else {
                            diag::line("launcher: the room profile has the host's addons");
                            m.played.room();
                        }
                        for line in &lines {
                            diag::line(format!("launcher: {line}"));
                        }
                        let out = m.session.as_ref().and_then(|session| {
                            let out = session.state().launch.map(|a| a.seq);
                            session.update_local(&local);
                            out
                        });
                        // The session has the fingerprint either way, so the host sees what differs too.
                        match stopped {
                            Some(why) => {
                                diag::line(format!("launcher: the room's game doesn't start: {why}"));
                                Err(why)
                            }
                            None => Ok(fix::Handed {
                                print: local.fingerprint.digest.clone(),
                                out,
                            }),
                        }
                    }
                    Err(why) => {
                        diag::line(format!("launcher: couldn't build the room's addons: {why}"));
                        Err(why)
                    }
                };
                m.fix.finish(result, Instant::now());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the League Stewarding page the host's game names, off the UI thread.
    pub(super) fn read_steward<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (m, needs) = host.split();
        let Some(dir) = needs.game_dir.map(Path::to_path_buf) else {
            return;
        };
        let started = steward::process_started(needs.processes, &dir);
        let store = needs.store.clone();
        m.steward.reading = true;
        cx.spawn(async move |this, cx| {
            let url = cx
                .background_executor()
                .spawn(async move { steward::read(&store, &dir, started) })
                .await;
            this.update(cx, |host, cx| {
                let (m, needs) = host.split();
                let offered = m.steward_offered(needs.running);
                if m.steward.took(url, offered, Instant::now()) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Closes the copy's F1 25 so the room can start it. False when a stop failed, which a notice says.
    pub(super) fn close_game<H: Host<Self>>(host: &mut H, window: &mut Window, cx: &mut Context<H>) -> bool {
        let (m, needs) = host.split();
        let Some(dir) = needs.game_dir else {
            return true;
        };
        let pids: Vec<u32> = needs
            .processes
            .iter()
            .filter(|g| g.is_in(dir))
            .map(|g| g.pid)
            .collect();
        if pids.is_empty() {
            return true;
        }
        swofty_core::session::request_stop(&needs.store.root);
        for pid in &pids {
            if let Err(e) = swofty_core::platform::process::stop_process(*pid) {
                crate::app::app_log::action("stop f1 25").failed(&e);
                window.notify(Notification::error(e.to_string()), cx);
                return false;
            }
        }
        m.game.closing = Some(pids);
        true
    }

    /// Closes the room's F1 25 when the player leaves the room, so a left-over game can't open Career on the
    /// room's borrowed registry ids and save over a real career. It logs a stop failure rather than notifying,
    /// as the leave paths carry no window; the game exiting on its own already leaves the room through
    /// [`Multiplayer::watch_game`], which this does not touch.
    pub(super) fn close_room_game<H: Host<Self>>(host: &mut H) -> bool {
        let (m, needs) = host.split();
        let Some(dir) = needs.game_dir else {
            return false;
        };
        let pids: Vec<u32> = needs
            .processes
            .iter()
            .filter(|g| g.is_in(dir))
            .map(|g| g.pid)
            .collect();
        if pids.is_empty() {
            return false;
        }
        swofty_core::session::request_stop(&needs.store.root);
        let mut closing = Vec::new();
        for pid in &pids {
            match swofty_core::platform::process::stop_process(*pid) {
                Ok(()) => closing.push(*pid),
                Err(e) => crate::app::app_log::action("stop f1 25").failed(&e),
            }
        }
        let closed = !closing.is_empty();
        if closed {
            m.game.closing = Some(closing);
        }
        closed
    }

    /// Leaves the room and closes its F1 25, opening the outro interstitial while the close runs. Shared by the
    /// Leave button and the tick's watch for the game going back to the main menu. True when a room was left.
    pub(super) fn leave_and_close<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) -> bool {
        if !host.split().0.leave() {
            return false;
        }
        if Self::close_room_game(host) {
            host.split().0.outro = Some(std::time::Instant::now());
            cx.spawn(async move |this, cx| {
                for _ in 0..OUTRO.as_secs() {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        true
    }

    /// Cancels the room's Play while it waits on its checks or a prompt once the session no longer asks for
    /// it: the room ended, is being left, or the session withdrew its ask.
    fn withdraw<H: Host<Self> + PromptHost<Launching>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        let m = <H as Host<Self>>::split(host).0;
        let Some(withdrawn) = m.game.withdraw(m.session.as_ref(), m.leaving) else {
            return;
        };
        diag::line(
            "launch: the session no longer asks for this launch of F1 25; the room's Play is cancelled",
        );
        match withdrawn {
            Withdrawn::Checks => <H as Host<Launching>>::split(host).0.play_pending.cancel(),
            Withdrawn::Prompt if window.has_active_dialog(cx) => window.close_dialog(cx),
            Withdrawn::Prompt => {}
        }
        cx.notify();
    }

    /// Starts F1 25 for the room when the session asks, the game is closed and the launcher has put the
    /// game folder back. The session's state and the host's print are read afresh, so an ask that comes with
    /// the host's addons waits for their match ([`fix::RoomFix::waits`]).
    pub(super) fn launch<H: Host<Self> + PromptHost<Launching>>(
        host: &mut H,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        let (m, needs) = <H as Host<Self>>::split(host);
        let Some(session) = &m.session else {
            return;
        };
        let Some(ask) = m
            .game
            .due(session, needs.busy || needs.running || needs.play_waits)
        else {
            return;
        };
        if !m
            .game
            .check_install(session, &ask, session.game_dir(), needs.game_dir)
        {
            cx.notify();
            return;
        }
        let (state, print) = (session.state(), session.host_print());
        if m.fix.waits(&state, print.as_ref(), &ask, Instant::now()) {
            return;
        }
        if m.game.memory.holds(others_wait(&state), Instant::now()) {
            cx.notify();
            return;
        }
        if let Some(dir) = needs.game_dir {
            diag::forget_status(dir);
        }
        let Some(mut room) = m.game.begin(session, ask, &needs.store.root) else {
            return;
        };
        room.any_addon = state.room.as_ref().is_some_and(RoomInfo::takes_any_addon);
        m.fix.took();
        if let Some(built) = m.played.built() {
            room.profile = Some(built.to_owned());
        }
        let vanilla = vanilla_room_note(needs.store, needs.profile, m.played.built());
        let started = Launching::play_for(host, Some(room), window, cx);
        if !started {
            <H as Host<Self>>::split(host).0.launch_result(false);
        } else if let Some(text) = vanilla {
            post(Notification::info(text).autohide(false), cx);
        }
        cx.notify();
    }
}

/// Asks before `delete` takes `career` from everyone in it.
fn ask_to_delete(career: &Career, delete: impl Fn(&mut App) + 'static, window: &mut Window, cx: &mut App) {
    let (question, warning) = (delete_question(career), delete_warning(career));
    let delete = Rc::new(delete);
    window.open_alert_dialog(cx, move |alert, _, _| {
        let delete = delete.clone();
        alert
            .width(px(460.))
            .title(question.clone())
            .description(warning.clone())
            .footer(Answers::danger(tr("Delete career")))
            .on_ok(move |_, _, cx| {
                delete(cx);
                true
            })
    });
}

#[cfg(test)]
mod tests {
    use gpui_kit::{App, TestAppContext, Window};
    use swofty_core::online::multiplayer::types::Career;

    use super::ask_to_delete;
    use crate::app::dialog_keys::testing::{Deleted, Question};

    fn delete_career(deleted: Deleted, window: &mut Window, cx: &mut App) {
        let career: Career = serde_json::from_value(serde_json::json!({
            "career_id": "4411", "created_at": 1_000, "updated_at": 5_000, "version": 12,
            "owner": "u1", "owned": true, "room": null,
            "members": [{"user_id": "u1", "name": "Ana"}, {"user_id": "u2", "name": "Ben"}],
        }))
        .unwrap();
        ask_to_delete(&career, move |_| deleted.add(), window, cx);
    }

    #[gpui_kit::test]
    fn a_career_stays_on_enter_after_a_click_on_the_title_strip(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).title_strip_then_enter_does_nothing();
    }

    #[gpui_kit::test]
    fn a_career_stays_on_enter_after_a_click_on_an_empty_spot(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).empty_spot_then_enter_cancels();
    }

    #[gpui_kit::test]
    fn a_career_goes_on_enter_on_its_own_button(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).tab_then_enter_deletes();
    }

    #[gpui_kit::test]
    fn a_career_stays_on_escape(cx: &mut TestAppContext) {
        Question::ask(cx, delete_career).escape_cancels();
    }
}
