//! What the DB Editor does: list the career saves, open one off the UI thread, move between its sections and
//! tables, apply edits, and write the save back (after a backup), export or import its database.

use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::career::Career;
use swofty_core::games::f1_manager_24::career::art::Art;
use swofty_core::games::f1_manager_24::career::dress;
use swofty_core::games::f1_manager_24::career::grid::Grid;
use swofty_core::games::f1_manager_24::career::{loc, names};
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, RoomCareer};
use swofty_core::games::f1_manager_24::saves::{self, Listed};
use swofty_i18n::{tr, trf};

use super::autosave::{DEBOUNCE, Flush, PATIENCE, POLL, Tick, flush};
use super::car::{Click, run_clicks};
use super::gate::{Stamp, refusal};
use super::{BulkEdit, CellEdit, EditAt, Layout, Opened, Pictures, Place};
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};

/// The saves the page lists: all but the careers of multiplayer rooms, which belong to the Multiplayer page; and
/// whether any were left out.
fn own(listed: Vec<Listed>) -> (Vec<Listed>, bool) {
    let (rooms, own): (Vec<Listed>, Vec<Listed>) = listed.into_iter().partition(|l| l.room);
    (own, !rooms.is_empty())
}

impl Shell {
    /// Opens the DB Editor page: the saves folder read again while no save is open.
    pub(crate) fn enter_save_editor(&mut self, cx: &mut Context<Self>) {
        if self.save_editor.open.is_none() {
            self.list_career_saves(cx);
        }
    }

    pub(crate) fn list_career_saves(&mut self, cx: &mut Context<Self>) {
        if self.save_editor.listing {
            return;
        }
        self.save_editor.listing = true;
        let game_dir = self.game.install.as_ref().map(|i| i.dir.clone());
        let root = self.store.root.clone();
        cx.spawn(async move |this, cx| {
            let (folder, listed, rooms, season_teams) = cx
                .background_executor()
                .spawn(async move {
                    let folder = saves::folder_for(game_dir.as_deref());
                    let listed = folder
                        .as_deref()
                        .map(|f| saves::career_type::typed(&root, saves::list(f)))
                        .unwrap_or_default();
                    let (listed, rooms) = own(listed);
                    let season_teams = dress::team_names(&root, &listed);
                    (folder, listed, rooms, season_teams)
                })
                .await;
            this.update(cx, |this, cx| {
                let e = &mut this.save_editor;
                e.listing = false;
                e.checked = true;
                e.folder = folder;
                e.listed = listed;
                e.rooms = rooms;
                e.season_teams = season_teams;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn open_career(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_editor.opening.is_some() {
            return;
        }
        self.save_editor.opening = Some(path.clone());
        let started = Instant::now();
        let root = self.store.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let career = Career::open_dressed(&path, &root).map_err(|e| e.to_string());
                    (path, career)
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.save_editor.opening = None;
                let (path, career) = opened;
                match career {
                    Ok(career) => {
                        crate::app::app_log::note(&format!(
                            "db editor: opened {} in {} ms",
                            path.display(),
                            started.elapsed().as_millis()
                        ));
                        this.save_editor.cell = None;
                        this.save_editor.open = Some(Opened::new(path, career));
                        this.career_room_check(cx);
                        this.career_clear_search(window, cx);
                        this.career_read_pictures(cx);
                        this.career_read_customs(cx);
                    }
                    Err(e) => {
                        crate::app::app_log::action("open a career save").failed(&e);
                        post(
                            Notification::error(trf!(
                                "{name} couldn't be opened: {e}",
                                name = path.file_name().unwrap_or_default().to_string_lossy(),
                                e = e
                            )),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads the open career's faces, logos and flags, and the game's English text for its mail, from the player's copy
    /// of the game, off the UI thread. Without a copy, or pictures in it, the page keeps its initials and team colours,
    /// and mail its keys' words.
    fn career_read_pictures(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self
            .games
            .side_of(GameId::F1Manager24)
            .and_then(|s| s.copy())
            .map(|f| f.dir.clone())
        else {
            return;
        };
        let text_dir = dir.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { loc::load_game_text(&text_dir) })
                .await;
            this.update(cx, |this, cx| {
                match read {
                    Ok(n) => {
                        crate::app::app_log::note(&format!("db editor: read {n} texts from the game"));
                        if let Some(open) = this.save_editor.open.as_mut() {
                            open.inbox.stale = true;
                        }
                    }
                    Err(e) => crate::app::app_log::note(&format!("db editor: no texts from the game: {e}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        let Some(open) = self.save_editor.open.as_ref() else {
            return;
        };
        let Some(wanted) = open.career.as_ref().and_then(|c| c.art_wanted().ok()) else {
            return;
        };
        let name = open.name.clone();
        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { Art::open(&dir).map(|art| (art.pictures(&wanted), wanted.faces, art)) })
                .await;
            this.update(cx, |this, cx| {
                match read {
                    Ok((read, faces, art)) => {
                        crate::app::app_log::note(&format!(
                            "db editor: read {} faces, {} logos, {} flags and {} track photos from the game in {} ms",
                            read.faces.len(),
                            read.logos.len(),
                            read.flags.len(),
                            read.tracks.len(),
                            started.elapsed().as_millis()
                        ));
                        if let Some(open) = this.save_editor.open.as_mut().filter(|o| o.name == name) {
                            open.pictures = Pictures::of(read);
                            open.pictures.opened(art, faces);
                            this.career_read_faces(cx);
                        }
                    }
                    Err(e) => {
                        crate::app::app_log::note(&format!("db editor: no pictures from the game: {e}"))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Back to the list of saves, once the edits not written yet are.
    pub(crate) fn close_career(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_editor.saving {
            return;
        }
        if self.career_pending() {
            self.career_flushed(window, cx, |this, _, cx| this.close_career_now(cx));
            return;
        }
        self.close_career_now(cx);
    }

    pub(crate) fn close_career_now(&mut self, cx: &mut Context<Self>) {
        self.save_editor.open = None;
        self.save_editor.cell = None;
        self.career_room_check(cx);
        self.list_career_saves(cx);
        cx.notify();
    }

    pub(crate) fn career_go(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        if open.place == place {
            return;
        }
        let table = matches!(open.place, Place::Table(_)) || matches!(place, Place::Table(_));
        let calendar = place == Place::Section("calendar");
        open.place = place;
        open.offset = 0;
        open.person = None;
        open.page = None;
        self.save_editor.cell = None;
        self.save_editor.bulk = None;
        self.save_editor.scroll.set_offset(Point::default());
        self.save_editor.grid_scroll.set_offset(Point::default());
        self.save_editor
            .rows_scroll
            .scroll_to_item(0, ScrollStrategy::Top);
        if table {
            self.career_clear_search(window, cx);
        }
        if calendar {
            self.career_read_customs(cx);
        }
        self.career_reload(cx);
    }

    pub(crate) fn career_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.layout = layout;
            self.save_editor.cell = None;
            cx.notify();
        }
    }

    pub(crate) fn career_car_part(&mut self, part: String, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.car_part = Some(part);
            cx.notify();
        }
    }

    fn career_clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor
            .search
            .update(cx, |s, cx| s.set_value("", window, cx));
    }

    fn career_search_text(&self, cx: &App) -> String {
        self.save_editor.search.read(cx).value().trim().to_owned()
    }

    pub(crate) fn career_reload(&mut self, cx: &mut Context<Self>) {
        let search = self.career_search_text(cx);
        if let Some(open) = self.save_editor.open.as_mut() {
            open.reload(&search);
        }
        self.career_read_faces(cx);
        self.career_touched(cx);
        cx.notify();
    }

    /// The search changed: a table's rows are read again from the first page, a section filters as it draws, and the
    /// sidebar counts what every section has of it.
    pub(crate) fn career_searched(&mut self, cx: &mut Context<Self>) {
        let table = self
            .save_editor
            .open
            .as_ref()
            .is_some_and(|o| matches!(o.place, Place::Table(_)));
        if table {
            if let Some(open) = self.save_editor.open.as_mut() {
                open.offset = 0;
            }
            self.career_reload(cx);
        } else {
            let search = self.career_search_text(cx);
            if let Some(open) = self.save_editor.open.as_mut() {
                open.find(&search);
            }
            cx.notify();
        }
    }

    pub(crate) fn career_page(&mut self, offset: i64, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.offset = offset.max(0);
        }
        self.career_reload(cx);
    }

    /// Applies typed `text` to the cell `at`; a refused edit says why and changes nothing.
    pub(crate) fn career_edit(&mut self, at: EditAt, text: String, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return;
        };
        let made = match &at {
            EditAt::Field { section, row, field } => career.set_field(section, *row, field, &text),
            EditAt::Raw { table, rowid, column } => career.set_raw(table, *rowid, column, &text),
        };
        if let Err(e) = made {
            post(Notification::warning(e.to_string()), cx);
        }
        self.career_reload(cx);
    }

    /// Takes a click of a score's − or + button. One made while the save is being written waits for the career to
    /// come back.
    pub(crate) fn career_step(&mut self, click: Click, cx: &mut Context<Self>) {
        if !self.save_editor.steppable() {
            return;
        }
        if let Some(open) = self.save_editor.open.as_mut() {
            open.clicks.push(click);
        }
        self.career_run_clicks(cx);
        self.career_reload(cx);
    }

    fn career_run_clicks(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        run_clicks(&mut open.clicks, open.career.as_mut(), |career, c| {
            if let Err(e) = career.step_score(c.row, c.whole_part, c.by) {
                post(Notification::warning(e.to_string()), cx);
            }
        });
    }

    pub(crate) fn career_swap(&mut self, a: i64, b: i64, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return;
        };
        match career.swap_seats(a, b) {
            Ok(made) => {
                if let Some(first) = made.first() {
                    let what = first.label.split(" (").next().unwrap_or_default().to_owned();
                    post(Notification::success(what), cx);
                }
            }
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    /// Adds a row to `section`: a copy of its row `from`, or a fresh one. A new person opens in the panel.
    pub(crate) fn career_add_row(
        &mut self,
        section: &'static str,
        from: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let people = open.people();
        let Some(career) = open.career.as_mut() else {
            return;
        };
        match career.add_row(section, from) {
            Ok((row, made)) => {
                if people {
                    open.person = Some(row);
                }
                if let Some(first) = made.first() {
                    post(Notification::success(first.label.clone()), cx);
                }
            }
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    /// Takes the row `row` away from `section`, when the section allows it.
    pub(crate) fn career_remove_row(&mut self, section: &'static str, row: i64, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_mut() else {
            return;
        };
        match career.remove_row(section, row) {
            Ok(made) => {
                if open.person == Some(row) {
                    open.person = None;
                }
                for list in open.compare.values_mut() {
                    list.retain(|id| *id != row);
                }
                if let Some(first) = made.first() {
                    post(Notification::success(first.label.clone()), cx);
                }
            }
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    /// Starts typing into the cell `at`, which shows `shown`; Enter or leaving the box applies it.
    pub(crate) fn career_start_cell(
        &mut self,
        at: EditAt,
        shown: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.save_editor.editable() {
            return;
        }
        if let Some(c) = self.save_editor.cell.as_ref()
            && c.at == at
        {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(shown.clone()));
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let key = at.clone();
        let sub = cx.subscribe_in(&input, window, move |this, state, ev: &InputEvent, _, cx| {
            if !matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let Some(cell) = this.save_editor.cell.take_if(|c| c.at == key) else {
                return;
            };
            let text = state.read(cx).value().trim().to_owned();
            if text != cell.shown {
                this.career_edit(cell.at, text, cx);
            }
            cx.notify();
        });
        self.save_editor.cell = Some(CellEdit {
            at,
            input,
            shown,
            _sub: sub,
        });
        cx.notify();
    }

    /// Takes back the last edit.
    pub(crate) fn career_undo(&mut self, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return;
        };
        match career.undo() {
            Ok(Some(label)) => post(Notification::success(trf!("Undone: {what}", what = label)), cx),
            Ok(None) => return,
            Err(e) => post(Notification::error(e.to_string()), cx),
        }
        self.save_editor.cell = None;
        self.career_reload(cx);
    }

    /// Whether edits wait to be written or a write is under way.
    pub(crate) fn career_pending(&self) -> bool {
        self.save_editor.saving || self.save_editor.open.as_ref().is_some_and(Opened::dirty)
    }

    /// Whether a write can be made now: the open career isn't held back.
    pub(crate) fn career_can_write(&self) -> bool {
        self.save_editor.saving || self.save_editor.editable()
    }

    /// Notes an edit, if the career changed since it was last looked at, and has it written after a quiet moment.
    fn career_touched(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_ref() else {
            return;
        };
        if !open
            .auto
            .edited(career.revision(), career.dirty(), Instant::now())
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| this.career_autosave_due(cx)).ok();
        })
        .detach();
    }

    fn career_autosave_due(&mut self, cx: &mut Context<Self>) {
        let editable = self.save_editor.editable();
        let Some(open) = self.save_editor.open.as_ref() else {
            return;
        };
        if open.auto.tick(Instant::now(), open.dirty(), editable) == Tick::Write {
            self.career_save(cx);
        }
        cx.notify();
    }

    /// Writes what waits now, without the quiet moment, and runs `then` once it is written. A write that can't happen
    /// or fails drops `then`: the reason shows in the editor's status.
    pub(crate) fn career_flushed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) {
        if !self.career_pending() {
            then(self, window, cx);
            return;
        }
        self.career_save(cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            loop {
                let next = this.update(cx, |this, cx| {
                    let e = &this.save_editor;
                    let next = flush(
                        this.career_pending(),
                        e.saving || e.opening.is_some(),
                        e.editable(),
                        e.open.as_ref().is_some_and(|o| o.auto.failed.is_some()),
                    );
                    if next == Flush::Write {
                        this.career_save(cx);
                    }
                    next
                });
                match next {
                    Ok(Flush::Done) => {
                        this.update_in(cx, |this, window, cx| then(this, window, cx)).ok();
                        return;
                    }
                    Ok(Flush::Stop) | Err(_) => return,
                    Ok(_) if started.elapsed() > PATIENCE => return,
                    Ok(_) => cx.background_executor().timer(POLL).await,
                }
            }
        })
        .detach();
    }

    /// Writes the open career back in the background. The first write of a session copies the file it replaces into
    /// the backups; the ones after it don't. A save the game or Steam wrote since it was opened is read again instead
    /// of written over.
    pub(crate) fn career_save(&mut self, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        if !open.dirty() {
            return;
        }
        if open.written_elsewhere() {
            self.career_reread(true, cx);
            return;
        }
        let Some(mut career) = open.career.take() else {
            return;
        };
        let name = open.name.clone();
        let mut session = open.auto.session.clone();
        let room = (self.save_editor.gate.room == RoomCareer::Host).then(|| {
            (
                career.path.clone(),
                mp::edit_summary(career.changes().iter().map(|c| c.label.as_str())),
            )
        });
        let sent = room.is_some();
        let key = career.meta().map(|m| m.career_id).unwrap_or_default();
        self.save_editor.saving = true;
        self.save_editor.cell = None;
        let root = self.store.root.clone();
        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            let (career, written, session) = cx
                .background_executor()
                .spawn(async move {
                    let written = match refusal(saves::game_running(), sent, &root, &key, &career.path) {
                        Some(why) => Err(why),
                        None => career.save_in(&root, &mut session).map_err(|e| e.to_string()),
                    };
                    (career, written, session)
                })
                .await;
            this.update(cx, |this, cx| {
                this.save_editor.saving = false;
                if let Some(open) = this.save_editor.open.as_mut() {
                    if written.is_ok() {
                        open.stamp = Stamp::of(&career.path);
                        open.auto.written();
                        open.auto.session = session;
                    }
                    open.career = Some(career);
                }
                this.career_run_clicks(cx);
                match written {
                    Ok(_) => {
                        crate::app::app_log::note(&format!(
                            "db editor: saved {name} in {} ms",
                            started.elapsed().as_millis()
                        ));
                        if let Some((path, summary)) = room {
                            this.manager_career_edited(path, summary, cx);
                        }
                    }
                    Err(e) => {
                        crate::app::app_log::action("save a career").failed(&e);
                        if let Some(open) = this.save_editor.open.as_mut() {
                            open.auto.failed(e);
                        }
                    }
                }
                this.career_room_check(cx);
                this.career_reload(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks before putting the save back as it was when this session opened it.
    pub(crate) fn career_revert_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self
            .save_editor
            .open
            .as_ref()
            .filter(|o| o.auto.session.is_some())
        else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            tr("Undo the changes made since you opened it?"),
            Some(&trf!(
                "{name} goes back to the way it was when you opened it. Every edit made since is lost.",
                name = open.name
            )),
            &[tr("Keep my changes"), tr("Undo changes")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.ok() == Some(1) {
                this.update(cx, |this, cx| this.career_revert(cx)).ok();
            }
        })
        .detach();
    }

    fn career_revert(&mut self, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let (Some(from), Some(path)) = (
            open.auto.session.clone(),
            open.career.as_ref().map(|c| c.path.clone()),
        ) else {
            return;
        };
        let room = self.save_editor.gate.room == RoomCareer::Host;
        let key = open
            .career
            .as_ref()
            .and_then(|c| c.meta())
            .map(|m| m.career_id)
            .unwrap_or_default();
        let root = self.store.root.clone();
        self.save_editor.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move {
                        match refusal(saves::game_running(), room, &root, &key, &path) {
                            Some(why) => Err(why),
                            None => saves::restore(&from, &path).map_err(|e| e.to_string()),
                        }
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                this.save_editor.saving = false;
                match done {
                    Ok(()) => {
                        if let Some(open) = this.save_editor.open.as_mut() {
                            open.stamp = Stamp::of(&path);
                        }
                        this.career_reread(false, cx);
                        if room {
                            let summary = mp::edit_summary(["Edits undone"]);
                            this.manager_career_edited(path, summary, cx);
                        }
                    }
                    Err(e) => {
                        crate::app::app_log::action("undo changes since a career was opened").failed(&e);
                        post(Notification::error(e), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Starts setting the field `field` on every row the section shows.
    pub(crate) fn career_bulk_start(&mut self, field: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.career_bulk_set(cx);
            }
        });
        self.save_editor.bulk = Some(BulkEdit {
            field,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    pub(crate) fn career_bulk_cancel(&mut self, cx: &mut Context<Self>) {
        self.save_editor.bulk = None;
        cx.notify();
    }

    /// Sets the typed value on every row the section shows, as one change; a refusal changes none of them.
    pub(crate) fn career_bulk_set(&mut self, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let words = names::terms(&self.career_search_text(cx));
        let Some(bulk) = self.save_editor.bulk.as_ref() else {
            return;
        };
        let (field, text) = (bulk.field.clone(), bulk.input.read(cx).value().trim().to_owned());
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let (Some(section), Some(view)) = (open.section(), open.view.as_ref()) else {
            return;
        };
        let rows: Vec<i64> = view
            .rows
            .iter()
            .filter(|r| r.matches(&words))
            .map(|r| r.id)
            .collect();
        let Some(career) = open.career.as_mut() else {
            return;
        };
        match career.set_rows(section, &rows, &field, &text) {
            Ok(_) => self.save_editor.bulk = None,
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    /// Makes the preset `id` across the career, as one change.
    pub(crate) fn career_preset(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return;
        };
        match career.preset(id) {
            Ok(made) if made.is_empty() => {
                post(Notification::info(tr("The preset had nothing to change.")), cx)
            }
            Ok(_) => {}
            Err(e) => post(Notification::warning(e.to_string()), cx),
        }
        self.career_reload(cx);
    }

    /// Writes who holds every seat, with contracts and race numbers, to a JSON file the player picks.
    pub(crate) fn career_grid_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_ref() else {
            return;
        };
        let file = format!("{}-grid.json", open.name);
        let rx = cx.prompt_for_new_path(&dirs_start(), Some(&file));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(career) = this.save_editor.open.as_ref().and_then(|o| o.career.as_ref()) else {
                    return;
                };
                let written = career
                    .grid()
                    .and_then(|g| g.to_json())
                    .map_err(|e| e.to_string())
                    .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()));
                match written {
                    Ok(()) => post(
                        Notification::success(trf!("Grid written to {path}", path = path.display())),
                        cx,
                    ),
                    Err(e) => post(Notification::error(e), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a grid from a JSON file the player picks into the career, as one change, and says who it left out.
    pub(crate) fn career_grid_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.save_editor.editable() {
                    return;
                }
                let Some(career) = this.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
                    return;
                };
                let imported = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| Grid::from_json(&text).map_err(|e| e.to_string()))
                    .and_then(|grid| career.import_grid(&grid).map_err(|e| e.to_string()));
                match imported {
                    Ok((notes, _)) if notes.is_empty() => {}
                    Ok((notes, _)) => post(Notification::info(notes.join("\n")), cx),
                    Err(e) => post(Notification::warning(e), cx),
                }
                this.career_reload(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn career_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_ref() else {
            return;
        };
        let file = format!("{}.db", open.name);
        let start = dirs_start();
        let rx = cx.prompt_for_new_path(&start, Some(&file));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(career) = this.save_editor.open.as_ref().and_then(|o| o.career.as_ref()) else {
                    return;
                };
                match career.export(&path) {
                    Ok(()) => post(
                        Notification::success(trf!("Database written to {path}", path = path.display())),
                        cx,
                    ),
                    Err(e) => post(Notification::error(e.to_string()), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn career_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.save_editor.editable() {
                    return;
                }
                let Some(career) = this.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
                    return;
                };
                match career.import(&path) {
                    Ok(()) => post(
                        Notification::info(trf!(
                            "{path} is loaded in place of the career's database. It is written into the save in a moment.",
                            path = path.display()
                        )),
                        cx,
                    ),
                    Err(e) => post(Notification::error(e.to_string()), cx),
                }
                this.career_reload(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn career_pick(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut() {
            open.person = (open.person != Some(id)).then_some(id);
            self.save_editor.cell = None;
            self.career_read_faces(cx);
            cx.notify();
        }
    }

    /// Adds a person to the comparison of their section, or takes them out; four at most.
    pub(crate) fn career_compare(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(section) = open.section() else {
            return;
        };
        let list = open.compare.entry(section).or_default();
        match list.iter().position(|x| *x == id) {
            Some(at) => {
                list.remove(at);
            }
            None if list.len() < 4 => list.push(id),
            None => {}
        }
        cx.notify();
    }

    pub(crate) fn career_clear_compare(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.save_editor.open.as_mut()
            && let Some(section) = open.section()
        {
            open.compare.remove(section);
            cx.notify();
        }
    }
}

fn dirs_start() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use core::prelude::v1::test;
    use swofty_core::games::f1_manager_24::saves::Listed;

    use super::own;

    fn save(name: &str, room: bool) -> Listed {
        Listed {
            path: PathBuf::from(format!("{name}.sav")),
            name: name.to_owned(),
            modified: 0,
            size: 1,
            meta: None,
            career: None,
            room,
        }
    }

    #[test]
    fn the_page_leaves_out_the_careers_of_rooms_and_says_so_only_then() {
        let names = |l: &[Listed]| l.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        let (left, rooms) = own(vec![
            save("save9", true),
            save("save1", false),
            save("autosave", false),
        ]);
        assert_eq!(names(&left), ["save1", "autosave"], "in the order they came");
        assert!(rooms);
        let (left, rooms) = own(vec![save("save1", false)]);
        assert_eq!((left.len(), rooms), (1, false));
        let (left, rooms) = own(vec![save("save9", true)]);
        assert!(left.is_empty() && rooms);
    }
}
