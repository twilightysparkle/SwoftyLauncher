//! The box with the room's addons this computer still needs: a row for each with how far it is, in the join dialog
//! and on the room's page. The downloads belong to the page, so they go on while the dialog is closed.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::multiplayer::{self as mp, AddonAt, Got, Look, MissingAddon, NotGot};
use swofty_i18n::{tr, trf, trn};

use super::live_room::session_open;
use super::manager::{Dialog, Join, Work, can_update_addons};
use crate::app::app_log::note;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, font_px, line_px, px};
use crate::ui::theme::Palette;
use crate::ui::{ProgressBar, badge, format};

/// A row's height, the same in every state.
const ROW: f32 = 46.;
const TICK: Duration = Duration::from_millis(150);
/// What the module's line about missing addons names, the one problem this box solves.
const ADDON_PROBLEM: &str = "Get room addons";
/// The ids of the addons a career is made from start with this, or are the one that takes it through the seasons.
const SEASONS: &str = "swofty.f1m-seasons-";
const PROGRESSIVE: &str = swofty_core::games::f1_manager_24::seasons::advance::ADDON;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum State {
    /// The player hasn't asked for it.
    Idle,
    Waiting,
    Downloading(u64),
    /// It waits for another change of the addons.
    Held,
    Installing,
    Ready,
    Failed(NotGot),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub(super) addon: MissingAddon,
    /// Its name and the size of its download, once the registry said them.
    pub(super) name: Option<String>,
    pub(super) size: Option<u64>,
    pub(super) state: State,
}

impl Row {
    pub(super) fn new(addon: &MissingAddon, state: State) -> Self {
        Self {
            addon: addon.clone(),
            name: None,
            size: None,
            state,
        }
    }

    fn is(&self, addon: &MissingAddon) -> bool {
        self.addon.id == addon.id && self.addon.version == addon.version
    }

    pub(super) fn heard(&mut self, got: Got) {
        match got {
            Got::Found { name, size } => {
                self.name = Some(name);
                self.size = Some(size);
                self.state = State::Downloading(0);
            }
            Got::Bytes(n) => self.state = State::Downloading(n),
            Got::Held => self.state = State::Held,
            Got::Installing => self.state = State::Installing,
        }
    }

    /// How much of its download is here, from 0 to 1.
    pub(super) fn fraction(&self) -> f32 {
        match (&self.state, self.size) {
            (State::Downloading(n), Some(size)) if size > 0 => (*n as f32 / size as f32).min(1.),
            (State::Held | State::Installing | State::Ready, _) => 1.,
            _ => 0.,
        }
    }

    fn busy(&self) -> bool {
        matches!(
            self.state,
            State::Downloading(_) | State::Held | State::Installing
        )
    }
}

type Rows = Arc<Mutex<Vec<Row>>>;

fn lock(rows: &Mutex<Vec<Row>>) -> MutexGuard<'_, Vec<Row>> {
    rows.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The room addons on their way here.
#[derive(Default)]
pub(crate) struct Getting {
    rows: Rows,
    running: bool,
    /// The row the list last went to by itself.
    followed: Option<usize>,
    /// Where it put the list then. Anywhere else, the player scrolled, and the list stays there.
    put: Pixels,
    scroll: ScrollHandle,
    smooth: crate::ui::scroll::SmoothScroll,
}

impl Getting {
    pub(super) fn preview(rows: Vec<Row>) -> Self {
        Self {
            running: rows.iter().any(Row::busy),
            rows: Arc::new(Mutex::new(rows)),
            ..Self::default()
        }
    }

    pub(super) fn running(&self) -> bool {
        self.running
    }

    /// Adds `wanted` to what is got: new ones wait, failed ones wait again, the others go on as they are.
    pub(super) fn ask(&mut self, wanted: &[MissingAddon]) {
        let mut rows = lock(&self.rows);
        for addon in wanted {
            match rows.iter_mut().find(|r| r.is(addon)) {
                Some(row) if matches!(row.state, State::Failed(_)) => row.state = State::Waiting,
                Some(_) => {}
                None => rows.push(Row::new(addon, State::Waiting)),
            }
        }
    }

    /// Lets go of the ready ones while nothing runs: the next list, read from the disk, says what is still missing.
    pub(super) fn settle(&mut self) {
        if !self.running {
            lock(&self.rows).retain(|r| r.state != State::Ready);
            self.followed = None;
        }
    }

    /// The addons `wanted` in their order, each as far as it is.
    pub(super) fn shown(&self, wanted: &[MissingAddon]) -> Vec<Row> {
        let rows = lock(&self.rows);
        wanted
            .iter()
            .map(|a| {
                rows.iter()
                    .find(|r| r.is(a))
                    .cloned()
                    .unwrap_or_else(|| Row::new(a, State::Idle))
            })
            .collect()
    }

    pub(super) fn all_ready(&self, wanted: &[MissingAddon]) -> bool {
        !wanted.is_empty() && self.shown(wanted).iter().all(|r| r.state == State::Ready)
    }

    fn waiting(&self) -> bool {
        lock(&self.rows).iter().any(|r| r.state == State::Waiting)
    }

    /// The row of `wanted` to look at: the one that is got now, or the first that failed once none is left to get.
    fn at(&self, wanted: &[MissingAddon]) -> Option<usize> {
        let rows = self.shown(wanted);
        let failed = |r: &Row| matches!(r.state, State::Failed(_));
        rows.iter().position(Row::busy).or_else(|| {
            let left = rows.iter().any(|r| r.state == State::Waiting);
            rows.iter().position(failed).filter(|_| !left)
        })
    }

    /// Scrolls the list of `wanted` to the row to look at, once for each, unless the player scrolled it.
    fn follow(&mut self, wanted: &[MissingAddon]) {
        let active = self.at(wanted);
        let here = self.scroll.offset();
        let scrolled = (here.y - self.put).abs() > px(1.);
        if let Some(i) = active.filter(|_| active != self.followed && !scrolled) {
            let to = px(ROW * (i as f32 - 1.).max(0.));
            self.put = -to.min(self.scroll.max_offset().y);
            self.scroll.set_offset(point(here.x, self.put));
        }
        self.followed = active.or(self.followed);
    }
}

/// What [`Off`] was read for: the room, its career and set, and the addons on here.
#[derive(Debug, Clone, PartialEq)]
struct OffFor {
    room: String,
    career: Option<String>,
    set: Vec<AddonAt>,
    on: Vec<String>,
}

/// The player's own addons that are off while they play in the room, by name.
#[derive(Default)]
pub(crate) struct Off {
    read_for: Option<OffFor>,
    names: Vec<String>,
}

impl Off {
    pub(super) fn preview(names: &[&str]) -> Self {
        Self {
            read_for: None,
            names: names.iter().map(|n| (*n).to_owned()).collect(),
        }
    }
}

/// The addons installed here, by id and version, as the page last saw them.
#[derive(Default)]
pub(crate) struct Installed(Option<Vec<(String, String)>>);

impl Installed {
    /// Whether they are others than the last time, or the first ones.
    pub(super) fn changed(&mut self, now: Vec<(String, String)>) -> bool {
        let changed = self.0.as_ref() != Some(&now);
        self.0 = Some(now);
        changed
    }
}

/// The addon the room's career is made from that is in the room's `set` but not `on` here, so an update of the set would
/// take it out. Another version of it goes in for the room's.
pub(super) fn season_dropped(set: &[AddonAt], on: impl Fn(&str) -> bool) -> Option<&str> {
    let season = |id: &str| id.starts_with(SEASONS) || id == PROGRESSIVE;
    set.iter().map(|a| a.id.as_str()).find(|id| season(id) && !on(id))
}

/// Why the room's set keeps the addon `name` that its career is made from.
fn career_needs(name: &str) -> String {
    trf!("The room's career needs {addon}.", addon = name)
}

/// Why the host can't update the room's addons while `name`, which its career is made from, isn't on here.
pub(super) fn update_refused(name: &str) -> String {
    format!(
        "{} {}",
        career_needs(name),
        tr("Install it and turn it on first.")
    )
}

/// `text` about an update of the room's addons, with the one thing the launcher can't check for the host.
fn with_tracks(text: &str) -> String {
    format!("{text} {}", tr("Only leave out tracks this career doesn't use."))
}

/// What stops the host's start in a room whose addons `missing` aren't installed here, each by the name `name` knows it
/// by, and the ways out. The update is none while it would take out `season` ([`season_dropped`]). None when nothing is
/// missing.
pub(super) fn host_lacks(
    missing: &[MissingAddon],
    season: Option<&str>,
    name: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let known = |id: &str| name(id).unwrap_or_else(|| id.to_owned());
    let names: Vec<String> = missing
        .iter()
        .map(|a| format!("{} {}", known(&a.id), a.version))
        .collect();
    let addons = names.join(", ");
    (!names.is_empty()).then(|| match season {
        Some(id) => format!(
            "{} {}",
            trf!(
                "These room addons aren't installed here at the room's version: {addons}. Get room addons on the Multiplayer page installs them.",
                addons = addons
            ),
            career_needs(&known(id))
        ),
        None => with_tracks(&trf!(
            "These room addons aren't installed here at the room's version: {addons}. On the Multiplayer page, Get room addons installs them, and Update room addons makes the ones you have on now the room's instead.",
            addons = addons
        )),
    })
}

/// Gets the waiting `rows` one after the other with `get`. One that fails doesn't stop the ones after it.
pub(super) fn work(rows: &Mutex<Vec<Row>>, get: impl Fn(&MissingAddon, &dyn Fn(Got)) -> Result<(), NotGot>) {
    loop {
        let next = lock(rows)
            .iter_mut()
            .find(|r| r.state == State::Waiting)
            .map(|r| {
                r.state = State::Downloading(0);
                r.addon.clone()
            });
        let Some(addon) = next else { return };
        let set = |change: &dyn Fn(&mut Row)| {
            if let Some(row) = lock(rows).iter_mut().find(|r| r.is(&addon)) {
                change(row);
            }
        };
        let ended = match get(&addon, &|got| set(&|row| row.heard(got.clone()))) {
            Ok(()) => State::Ready,
            Err(why) => State::Failed(why),
        };
        set(&|row| row.state = ended.clone());
    }
}

/// Gets `addon` and writes how it went to the log.
fn get(root: &Path, token: Option<&str>, addon: &MissingAddon, report: &dyn Fn(Got)) -> Result<(), NotGot> {
    let got = mp::get_room_addon(root, token, addon, report);
    match &got {
        Ok(line) => note(&format!("multiplayer: F1 Manager 2024: room addons: {line}")),
        Err(why) => note(&format!(
            "multiplayer: F1 Manager 2024: room addons: {} {} failed: {}",
            addon.id,
            addon.version,
            why.detail()
        )),
    }
    got.map(drop)
}

/// How many of `count` rows a window of `height` layout units shows; the others are scrolled to. It depends on
/// nothing else, so the box keeps its height while the rows change.
pub(super) fn rows_in_view(count: usize, height: f32) -> usize {
    let most = match height {
        h if h < 860. => 2,
        h if h < 1000. => 3,
        h if h < 1150. => 4,
        _ => 5,
    };
    count.min(most)
}

/// How far the whole list is, from 0 to 1: by bytes once every size is known, by addons before.
pub(super) fn total(rows: &[Row]) -> f32 {
    let sizes: Option<Vec<u64>> = rows.iter().map(|r| r.size).collect();
    match sizes.map(|s| s.iter().sum::<u64>()) {
        Some(all) if all > 0 => {
            rows.iter()
                .map(|r| r.fraction() as f64 * r.size.unwrap_or(0) as f64)
                .sum::<f64>() as f32
                / all as f32
        }
        _ => rows.iter().map(Row::fraction).sum::<f32>() / rows.len().max(1) as f32,
    }
}

/// Why it failed, for the player.
pub(super) fn reason(why: &NotGot) -> &'static str {
    match why {
        NotGot::Offline(_) => tr("The download broke off. Check your connection."),
        NotGot::Unlisted(_) => {
            tr("This version is no longer offered. Ask the host to update the room's addons.")
        }
        NotGot::DiskFull(_) => tr("There isn't enough free space on the disk."),
        NotGot::Failed(_) => tr("It couldn't be installed."),
    }
}

/// The problems of the room looked at that this box doesn't solve.
pub(super) fn other_problems<'a>(look: &'a Look, addons: &[MissingAddon]) -> Vec<&'a str> {
    look.problems
        .iter()
        .map(String::as_str)
        .filter(|p| addons.is_empty() || !p.contains(ADDON_PROBLEM))
        .collect()
}

/// The rows, as many as the window has room for.
#[derive(IntoElement)]
struct Frame {
    count: usize,
    list: Div,
}

impl RenderOnce for Frame {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let unit = f32::from(px(100.)) / 100.;
        let height = f32::from(window.viewport_size().height) / unit;
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w_full()
            .h(px(ROW * rows_in_view(self.count, height) as f32))
            .child(self.list)
    }
}

impl Shell {
    /// Gets the room's addons this computer doesn't have at the room's versions from the registry: the room this
    /// launcher is in, or the room looked at in the join dialog. Room sessions turn them on.
    pub(crate) fn manager_get_room_addons(&mut self, cx: &mut Context<Self>) {
        let (code, listed) = match (&self.manager.dialog, &self.manager.view.room) {
            (Some(Dialog::Join(j)), _) => match &j.look {
                Some(l) if l.room_addons => (Some(l.code.clone()), j.addons.clone()),
                _ => return,
            },
            (_, Some(r)) if r.room_addons => (None, self.manager.missing.clone()),
            _ => return,
        };
        if !listed.is_empty() {
            self.manager.error = None;
            self.manager.getting.ask(&listed);
            self.manager_addons_start(cx);
            return;
        }
        self.manager_run(
            Work::GetAddons,
            move |ask, client| {
                ask.with(|here| client.room_addons(&ask.token, here, code.as_deref()))
                    .map(|a| a.missing)
            },
            move |this, got: Result<Vec<MissingAddon>, String>, cx| match got {
                Ok(missing) if missing.is_empty() => post(
                    Notification::info(tr("You have every addon this room plays with.")),
                    cx,
                ),
                Ok(missing) => {
                    match this.manager.dialog.as_mut() {
                        Some(Dialog::Join(j)) => j.addons = missing.clone(),
                        _ => this.manager.missing = missing.clone(),
                    }
                    this.manager.getting.ask(&missing);
                    this.manager_addons_start(cx);
                }
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// Gets the waiting addons, unless that runs already.
    fn manager_addons_start(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.manager.getting.running || !self.manager.getting.waiting() {
            return;
        }
        self.manager.getting.running = true;
        self.manager.getting.put = self.manager.getting.scroll.offset().y;
        let rows = self.manager.getting.rows.clone();
        let root = self.store.root.clone();
        let token = self.manager_token();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .spawn(async move {
                    work(&rows, |addon, report| get(&root, token.as_deref(), addon, report));
                })
                .await;
            this.update(cx, |this, cx| {
                this.manager.getting.running = false;
                // One tried again right as the last one ended.
                match this.manager.getting.waiting() {
                    true => this.manager_addons_start(cx),
                    false => this.manager_addons_ended(cx),
                }
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let running = this.update(cx, |this, cx| {
                    let m = &mut this.manager;
                    match &m.dialog {
                        Some(Dialog::Join(j)) => m.getting.follow(&j.addons),
                        _ => m.getting.follow(&m.missing),
                    }
                    cx.notify();
                    this.manager.getting.running
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn manager_addons_ended(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.manager;
        if let Some(room) = &m.view.room {
            m.missing = mp::missing_room_addons(&self.store.root, room.played_set());
        }
        let rows = lock(&m.getting.rows).clone();
        if !matches!(&m.dialog, Some(Dialog::Join(_))) {
            m.getting.settle();
        }
        if m.dialog.is_none() && !rows.is_empty() && rows.iter().all(|r| r.state == State::Ready) {
            post(
                Notification::success(tr("You have every addon this room plays with.")),
                cx,
            );
        }
        self.manager_addons_check(cx);
        cx.notify();
    }

    /// Reads again which room addons are missing once the addons installed here changed: one removed while the room is
    /// open is missing right away. Addons on their way here are read when they are done.
    pub(super) fn manager_missing_check(&mut self, cx: &mut Context<Self>) {
        let Some(side) = self.games.side_of(GameId::F1Manager24) else {
            return;
        };
        let installed = side.listing.addons.iter();
        let now = installed
            .map(|a| (a.manifest.id.clone(), a.manifest.version.to_string()))
            .collect();
        let m = &mut self.manager;
        if !m.installed.changed(now) || m.getting.running {
            return;
        }
        let Some(room) = &m.view.room else {
            return;
        };
        let missing = mp::missing_room_addons(&self.store.root, room.played_set());
        if m.missing != missing {
            m.missing = missing;
            m.getting.settle();
            cx.notify();
        }
    }

    /// The host's "Update room addons" as the button `id`, for each place on the page that has it. None for a player.
    pub(super) fn manager_update_button(&self, id: &'static str, cx: &mut Context<Self>) -> Option<Button> {
        let m = &self.manager;
        m.view.room.as_ref().filter(|r| can_update_addons(r))?;
        let waits = session_open(self.manager_running(), m.view.other);
        Some(
            Button::new(id)
                .label(tr("Update room addons"))
                .tooltip(match self.manager_season_off() {
                    Some(season) => update_refused(&season),
                    None => with_tracks(tr(
                        "Make the addons you have on now the room's. Only between sessions.",
                    )),
                })
                .loading(m.working == Some(Work::UpdateAddons))
                .disabled(m.working.is_some() || waits.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.manager_update_room_addons(cx))),
        )
    }

    /// The addon the room's career is made from that isn't on here ([`season_dropped`]), by its name.
    fn manager_season_off(&self) -> Option<String> {
        let set = self.manager.view.room.as_ref()?.played_set();
        let side = self.games.side_of(GameId::F1Manager24);
        let on = |id: &str| {
            side.is_some_and(|s| s.listing.addons.iter().any(|a| a.enabled && a.manifest.id == id))
        };
        let id = season_dropped(set, on)?;
        Some(self.manager_addon_name(id).unwrap_or_else(|| id.to_owned()))
    }

    /// [`Self::manager_update_button`] beside "Get room addons". None while it would take the career's season out.
    pub(super) fn manager_update_beside(&self, id: &'static str, cx: &mut Context<Self>) -> Option<Button> {
        match self.manager_season_off() {
            Some(_) => None,
            None => self.manager_update_button(id, cx),
        }
    }

    /// Looks at the room in the join dialog again once all its addons are here, so that its box closes by itself.
    pub(super) fn manager_addons_check(&mut self, cx: &mut Context<Self>) {
        let m = &self.manager;
        let Some(Dialog::Join(j)) = &m.dialog else {
            return;
        };
        if j.asked_again || m.working.is_some() || m.getting.running || !m.getting.all_ready(&j.addons) {
            return;
        }
        self.manager_look_again(cx);
    }

    /// Reads which of the player's addons the room has off, when the room, its set or the addons on here changed.
    pub(super) fn manager_off_check(&mut self, cx: &mut Context<Self>) {
        let Some(room) = self.manager.view.room.clone().filter(|r| r.room_addons) else {
            self.manager.off = Off::default();
            return;
        };
        let on = self.games.side().map(|side| {
            let on = side.listing.addons.iter().filter(|a| a.enabled);
            on.map(|a| a.manifest.id.clone()).collect::<Vec<_>>()
        });
        let now = OffFor {
            room: room.code.clone(),
            career: room.career.clone(),
            set: room.played_set().to_vec(),
            on: on.unwrap_or_default(),
        };
        if self.manager.off.read_for.as_ref() == Some(&now) {
            return;
        }
        self.manager.off.read_for = Some(now.clone());
        let root = self.store.root.clone();
        let token = self.manager_token();
        cx.spawn(async move |this, cx| {
            let names = cx
                .background_executor()
                .spawn(async move {
                    let set = mp::session_set(room.played_set(), room.host, || {
                        mp::loaded()?.room_states(token.as_deref()?, &room)
                    });
                    set.map(|set| mp::off_in_room(&root, &set)).unwrap_or_default()
                })
                .await;
            this.update(cx, |this, cx| {
                let off = &mut this.manager.off;
                if off.read_for.as_ref() == Some(&now) && off.names != names {
                    off.names = names;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The room page's part about addons: the ones to get, and what the room has off. None when there is neither.
    pub(super) fn manager_room_addons(&self, p: Palette, cx: &mut Context<Self>) -> Option<Div> {
        let update = self.manager_update_beside("f1m-mp-box-update-addons", cx);
        let beside = update.is_some();
        let host = self.manager.view.room.as_ref().is_some_and(can_update_addons);
        let rows = self.manager_addons_rows(&self.manager.missing, update, p, cx);
        let lacks = beside && rows.is_some();
        let waits = session_open(self.manager_running(), self.manager.view.other).filter(|_| lacks);
        let off = &self.manager.off.names;
        let says = match (off.is_empty(), &rows) {
            (true, None) => return None,
            (true, Some(_)) => {
                tr("Room sessions turn on exactly the room's addons, and your own come back after.")
                    .to_owned()
            }
            (false, _) => trf!(
                "Off while you play in this room: {list}. They come back on after.",
                list = off.join(", ")
            ),
        };
        let season = self.manager_season_off().filter(|_| host);
        let says = match (season, lacks, host && !off.is_empty()) {
            (Some(season), ..) => format!("{} {says}", career_needs(&season)),
            (None, true, _) => format!(
                "{} {says}",
                with_tracks(tr(
                    "Get room addons installs what is missing here. Update room addons makes the ones you have on now the room's instead."
                ))
            ),
            (None, false, true) => format!(
                "{says} {}",
                with_tracks(tr(
                    "Update room addons sets the room's addons from the ones you have on."
                ))
            ),
            (None, false, false) => says,
        };
        let line = |text: String, colour: Hsla| {
            div()
                .w_full()
                .text_size(font_px(12.))
                .line_height(line_px(17.))
                .text_color(colour)
                .child(text)
        };
        Some(
            rows.unwrap_or_else(|| v_flex().w_full())
                .children(waits.map(|why| {
                    let what = tr("Update room addons");
                    line(format!("{what}: {why}"), p.warning)
                }))
                .child(line(says, p.text_muted)),
        )
    }

    pub(super) fn manager_addon_name(&self, id: &str) -> Option<String> {
        self.browser.find(id).map(|a| a.name.clone()).or_else(|| {
            let side = self.games.side()?;
            let found = side.listing.addons.iter().find(|a| a.manifest.id == id)?;
            Some(found.manifest.name.clone())
        })
    }

    /// The addons `wanted` for the room, a row for each. None without one.
    pub(super) fn manager_addons_box(
        &self,
        wanted: &[MissingAddon],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.manager_addons_rows(wanted, None, p, cx)
    }

    /// [`Self::manager_addons_box`] with the host's `update` beside its button.
    fn manager_addons_rows(
        &self,
        wanted: &[MissingAddon],
        update: Option<Button>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if wanted.is_empty() {
            return None;
        }
        let getting = &self.manager.getting;
        let rows: Vec<Row> = getting
            .shown(wanted)
            .into_iter()
            .map(|row| self.with_listing(row))
            .collect();
        let ready = rows.iter().filter(|r| r.state == State::Ready).count();
        let failed = rows
            .iter()
            .filter(|r| matches!(r.state, State::Failed(_)))
            .count();
        let idle = rows.iter().any(|r| r.state == State::Idle);
        let sizes: Option<u64> = rows.iter().map(|r| r.size).sum();
        let part = total(&rows);
        let line = match sizes.filter(|s| *s > 0) {
            Some(size) if ready + failed < rows.len() && !idle => trf!(
                "{done} of {size} \u{00b7} {percent}",
                done = format::size((size as f64 * part as f64) as u64),
                size = format::size(size),
                percent = format::percent(part)
            ),
            Some(size) if idle => trf!("{size} to download", size = format::size(size)),
            _ => String::new(),
        };
        let working = self.manager.working;
        let main = |label: &'static str| {
            Button::new("f1m-mp-get-addons")
                .primary()
                .tap_sm()
                .label(label)
                .loading(working == Some(Work::GetAddons))
                .disabled(working.is_some())
        };
        let action = if idle {
            Some(
                main(tr("Get room addons"))
                    .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
            )
        } else if ready == rows.len()
            && matches!(&self.manager.dialog, Some(Dialog::Join(j)) if j.asked_again)
        {
            Some(main(tr("Try again")).on_click(cx.listener(|this, _, _, cx| this.manager_look_again(cx))))
        } else if failed > 0 {
            let again = if failed > 1 {
                tr("Try all again")
            } else {
                tr("Try again")
            };
            Some(main(again).on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))))
        } else {
            None
        };
        let count = rows.len();
        let list = v_flex().id("f1m-mp-addon-list").w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, row)| self.manager_addon_row(i, row, p, cx)),
        );
        let list = getting
            .smooth
            .area("f1m-mp-addon-rows", list, &getting.scroll, cx);
        Some(
            v_flex()
                .flex_shrink_0()
                .w_full()
                .gap(px(8.))
                .child(
                    h_flex()
                        .h(px(20.))
                        .gap(px(12.))
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(trn(
                                    count,
                                    "This room needs {count} addon",
                                    "This room needs {count} addons",
                                )),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(trf!("{done} of {total} ready", done = ready, total = count)),
                        ),
                )
                .child(ProgressBar::new(part).height(3.).animated("f1m-mp-addons-all"))
                .child(Frame { count, list })
                .child(
                    h_flex()
                        .h(px(34.))
                        .gap(px(12.))
                        .items_center()
                        .when(failed > 0, |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(font_px(12.))
                                    .text_color(p.error)
                                    .child(trf!("{count} failed", count = failed)),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(12.))
                                .text_color(p.text_muted)
                                .child(line),
                        )
                        .children(update.map(|b| b.outline().tap_sm()))
                        .children(action),
                ),
        )
    }

    /// `row` with the name and the size this launcher's own lists have for it, where the registry said none yet.
    fn with_listing(&self, mut row: Row) -> Row {
        let listed = self.browser.find(&row.addon.id);
        row.name = row.name.or_else(|| self.manager_addon_name(&row.addon.id));
        row.size = row.size.or_else(|| {
            listed?
                .listed()
                .into_iter()
                .find(|v| v.version.to_string() == row.addon.version)
                .map(|v| v.size)
        });
        row
    }

    fn manager_addon_row(&self, i: usize, row: &Row, p: Palette, cx: &mut Context<Self>) -> Div {
        const ICON: f32 = 28.;
        let addon = row.addon.clone();
        let icon = self
            .catalog_icon_of(&addon.id, ICON, p)
            .or_else(|| {
                let side = self.games.side()?;
                let here = side.listing.addons.iter().find(|a| a.manifest.id == addon.id)?;
                let file = here
                    .icon
                    .clone()
                    .filter(|f| f.extension().is_none_or(|e| e != "svg"))?;
                Some(
                    div()
                        .size(px(ICON))
                        .flex_shrink_0()
                        .rounded(px(ICON * 0.22))
                        .overflow_hidden()
                        .child(img(file).size_full().rounded(px(ICON * 0.22))),
                )
            })
            .unwrap_or_else(|| badge(IconName::Package, ICON, p));
        let version = match &addon.have {
            Some(have) if *have != addon.version => {
                trf!("{have} to {version}", have = have, version = addon.version)
            }
            _ => addon.version.clone(),
        };
        let detail = match row.size {
            Some(size) => format!("{version} \u{00b7} {}", format::size(size)),
            None => version,
        };
        let small = |text: String, colour: Hsla| {
            div()
                .truncate()
                .text_size(font_px(12.))
                .text_color(colour)
                .child(text)
        };
        let under = match &row.state {
            State::Failed(why) => {
                let says = reason(why);
                let tip = SharedString::from(format!("{says}\n{}", why.detail()));
                small(says.to_owned(), p.error)
                    .id(("f1m-mp-addon-why", i))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .into_any_element()
            }
            _ => small(detail, p.text_muted).into_any_element(),
        };
        let side = match &row.state {
            State::Idle => None,
            State::Waiting | State::Held => {
                Some(small(tr("Waiting…").to_owned(), p.text_muted).into_any_element())
            }
            State::Downloading(_) => Some(
                v_flex()
                    .w(px(110.))
                    .gap(px(5.))
                    .items_end()
                    .child(small(format::percent(row.fraction()), p.text))
                    .child(
                        ProgressBar::new(row.fraction())
                            .height(3.)
                            .animated(("f1m-mp-addon-bar", i)),
                    )
                    .into_any_element(),
            ),
            State::Installing => Some(small(tr("Installing…").to_owned(), p.text).into_any_element()),
            State::Ready => Some(
                Icon::new(IconName::Check)
                    .size(px(15.))
                    .text_color(p.success)
                    .into_any_element(),
            ),
            State::Failed(_) => {
                let addon = addon.clone();
                Some(
                    Button::new(("f1m-mp-addon-again", i))
                        .outline()
                        .tap_xs()
                        .label(tr("Try again"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manager.getting.ask(std::slice::from_ref(&addon));
                            this.manager_addons_start(cx);
                        }))
                        .into_any_element(),
                )
            }
        };
        h_flex()
            .h(px(ROW))
            .flex_shrink_0()
            .w_full()
            .pr(px(20.))
            .gap(px(10.))
            .items_center()
            .overflow_hidden()
            .when(i > 0, |d| d.border_t_1().border_color(p.border_variant))
            .child(icon)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .truncate()
                            .text_size(font_px(13.))
                            .text_color(p.text)
                            .child(row.name.clone().unwrap_or(addon.id)),
                    )
                    .child(under),
            )
            .child(div().flex_shrink_0().children(side))
    }
}

impl Join {
    /// The room looked at again after its addons came: the team picked stays while it is free.
    pub(super) fn took_again(&mut self, look: Look, addons: Vec<MissingAddon>) {
        let free = |team: &i64| look.choices.iter().any(|c| c.team == *team && c.taken.is_none());
        let picked = self.team.filter(free);
        self.took(look, addons);
        self.team = picked.or(self.team);
        self.asked_again = false;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use swofty_core::games::f1_manager_24::multiplayer::{AddonAt, Choice, Got, Look, MissingAddon, NotGot};

    use super::{
        Getting, Installed, Join, Row, State, host_lacks, lock, other_problems, rows_in_view, season_dropped,
        total, update_refused, work,
    };

    fn addon(id: &str) -> MissingAddon {
        MissingAddon {
            id: id.into(),
            version: "1.2.12".into(),
            have: None,
        }
    }

    fn found(size: u64) -> Got {
        Got::Found {
            name: "2014 Season".into(),
            size,
        }
    }

    fn states(getting: &Getting, wanted: &[MissingAddon]) -> Vec<State> {
        getting.shown(wanted).into_iter().map(|r| r.state).collect()
    }

    #[test]
    fn a_rows_state_follows_its_download() {
        let mut row = Row::new(&addon("a.season"), State::Waiting);
        assert_eq!((row.fraction(), row.busy()), (0., false));
        row.heard(found(200));
        assert_eq!(row.name.as_deref(), Some("2014 Season"));
        assert_eq!((row.fraction(), row.busy()), (0., true));
        row.heard(Got::Bytes(50));
        assert_eq!(row.state, State::Downloading(50));
        assert_eq!(row.fraction(), 0.25);
        row.heard(Got::Installing);
        assert_eq!((row.state.clone(), row.fraction()), (State::Installing, 1.));
        row.heard(Got::Held);
        assert_eq!((row.state.clone(), row.busy()), (State::Held, true));

        let mut empty = Row::new(&addon("b.empty"), State::Waiting);
        empty.heard(found(0));
        empty.heard(Got::Bytes(0));
        assert_eq!(empty.fraction(), 0.);
    }

    #[test]
    fn the_total_counts_bytes_once_every_size_is_known() {
        let row = |size: Option<u64>, state: State| Row {
            size,
            ..Row::new(&addon("a"), state)
        };
        let known = [
            row(Some(300), State::Ready),
            row(Some(100), State::Downloading(20)),
        ];
        assert!((total(&known) - 0.8).abs() < 0.001);
        let unknown = [row(None, State::Ready), row(Some(100), State::Waiting)];
        assert_eq!(total(&unknown), 0.5);
        assert_eq!(total(&[]), 0.);
    }

    #[test]
    fn one_that_fails_leaves_the_others_going_and_is_tried_again_alone() {
        let wanted = [addon("a"), addon("b"), addon("c")];
        let mut getting = Getting::default();
        assert_eq!(states(&getting, &wanted), [State::Idle, State::Idle, State::Idle]);
        getting.ask(&wanted);
        let why = NotGot::Offline("reset".into());
        work(&getting.rows, |a, report| {
            report(found(100));
            match a.id.as_str() {
                "b" => Err(why.clone()),
                _ => Ok(()),
            }
        });
        let failed = State::Failed(why);
        assert_eq!(states(&getting, &wanted), [State::Ready, failed, State::Ready]);
        assert!(!getting.all_ready(&wanted));

        getting.ask(&wanted[1..2]);
        assert_eq!(
            states(&getting, &wanted),
            [State::Ready, State::Waiting, State::Ready]
        );
        let tried = Mutex::new(Vec::new());
        work(&getting.rows, |a, _| {
            tried.lock().unwrap().push(a.id.clone());
            Ok(())
        });
        assert_eq!(*tried.lock().unwrap(), ["b"]);
        assert!(getting.all_ready(&wanted));
        assert!(!getting.all_ready(&[]));
    }

    #[test]
    fn a_dialog_opened_again_shows_the_running_download() {
        let wanted = [addon("a"), addon("b")];
        let mut getting = Getting::default();
        getting.ask(&wanted);
        getting.running = true;
        lock(&getting.rows)[0].heard(found(100));
        lock(&getting.rows)[0].heard(Got::Bytes(40));
        // What a look does before it shows its room.
        getting.settle();
        assert_eq!(
            states(&getting, &wanted),
            [State::Downloading(40), State::Waiting]
        );
        getting.ask(&wanted);
        assert_eq!(lock(&getting.rows).len(), 2, "asked twice, got once");
        assert_eq!(
            states(&getting, &wanted),
            [State::Downloading(40), State::Waiting]
        );
        let other = MissingAddon {
            version: "1.3.0".into(),
            ..addon("a")
        };
        assert_eq!(
            states(&getting, &[other]),
            [State::Idle],
            "another room's version"
        );
        getting.running = false;
        lock(&getting.rows)[0].state = State::Ready;
        getting.settle();
        assert_eq!(states(&getting, &wanted), [State::Idle, State::Waiting]);
    }

    #[test]
    fn the_list_goes_to_the_row_that_is_got_and_then_to_one_that_failed() {
        let wanted = [addon("a"), addon("b"), addon("c")];
        let at = |states: [State; 3]| {
            let rows = wanted.iter().zip(states).map(|(a, s)| Row::new(a, s)).collect();
            Getting::preview(rows).at(&wanted)
        };
        let failed = || State::Failed(NotGot::Offline("no way out".into()));
        assert_eq!(at([State::Ready, failed(), State::Downloading(1)]), Some(2));
        assert_eq!(
            at([failed(), State::Ready, State::Waiting]),
            None,
            "one is still to get"
        );
        assert_eq!(at([State::Ready, State::Ready, failed()]), Some(2));
        assert_eq!(at([State::Ready, State::Ready, State::Ready]), None);
    }

    #[test]
    fn the_list_keeps_its_height_with_any_number_of_rows() {
        assert_eq!(rows_in_view(1, 800.), 1);
        for (height, rows) in [(800., 2), (900., 3), (1100., 4), (1400., 5)] {
            assert_eq!(rows_in_view(6, height), rows.min(6));
            assert_eq!(
                rows_in_view(20, height),
                rows,
                "twenty take no more room than six"
            );
        }
    }

    #[test]
    fn only_the_problem_this_box_solves_leaves_the_red_callout() {
        let addons = "get the room's addons first (Get room addons), at the room's versions: a 1.2.12";
        let build = "your F1 Manager 2024 is build 1 and the host's is build 2";
        let look = Look {
            problems: vec![build.into(), addons.into()],
            ..Look::default()
        };
        assert_eq!(other_problems(&look, &[addon("a")]), [build]);
        assert_eq!(
            other_problems(&look, &[]),
            [build, addons],
            "no row to show instead"
        );
    }

    #[test]
    fn a_host_without_a_room_addon_hears_both_ways_out() {
        let name = |id: &str| (id == "a.season").then(|| "2014 Season".to_owned());
        assert_eq!(host_lacks(&[], None, name), None);
        let why = host_lacks(&[addon("a.season"), addon("b.look")], None, name).unwrap();
        for part in [
            "2014 Season 1.2.12, b.look 1.2.12",
            "Get room addons",
            "Update room addons",
        ] {
            assert!(why.contains(part), "{part}: {why}");
        }
    }

    #[test]
    fn a_host_is_never_told_to_update_the_careers_season_away() {
        let at = |id: &str| AddonAt {
            id: id.into(),
            version: "1.0.0".into(),
        };
        let season = "swofty.f1m-seasons-2014";
        for pack in [season, "swofty.f1m-progressive"] {
            let set = [at("b.look"), at(pack)];
            assert_eq!(season_dropped(&set, |_| false), Some(pack), "gone or off");
            assert_eq!(season_dropped(&set, |id| id == "b.look"), Some(pack));
            assert_eq!(
                season_dropped(&set, |id| id == pack),
                None,
                "{pack} is on, maybe at another version"
            );
        }
        assert_eq!(season_dropped(&[at("b.look")], |_| false), None);
        let lacks = [addon(season), addon("b.look")];
        let name = |id: &str| (id == season).then(|| "SWOFTY 2014".to_owned());
        let why = host_lacks(&lacks, Some(season), name).unwrap();
        assert!(why.contains("Get room addons"), "{why}");
        assert!(why.ends_with("The room's career needs SWOFTY 2014."), "{why}");
        assert!(!why.contains("Update room addons"), "{why}");
        assert!(update_refused("SWOFTY 2014").contains("needs SWOFTY 2014"));
    }

    #[test]
    fn a_host_told_of_the_update_is_warned_about_the_careers_tracks() {
        let why = host_lacks(&[addon("a.track")], None, |_| None).unwrap();
        assert!(why.contains("Update room addons"), "{why}");
        assert!(
            why.ends_with("Only leave out tracks this career doesn't use."),
            "{why}"
        );
        assert!(!why.contains("no longer need"), "{why}");
    }

    #[test]
    fn an_addon_removed_or_changed_while_the_room_is_open_is_noticed_once() {
        let at = |id: &str, version: &str| (id.to_owned(), version.to_owned());
        let mut seen = Installed::default();
        assert!(seen.changed(vec![at("a", "1.0.0"), at("b", "1.0.0")]));
        assert!(!seen.changed(vec![at("a", "1.0.0"), at("b", "1.0.0")]));
        assert!(seen.changed(vec![at("a", "1.0.0"), at("b", "1.0.1")]));
        assert!(seen.changed(vec![at("a", "1.0.0")]));
        assert!(!seen.changed(vec![at("a", "1.0.0")]));
        assert!(seen.changed(Vec::new()), "the last one");
        assert!(!seen.changed(Vec::new()));
    }

    #[test]
    fn the_team_picked_stays_when_the_room_is_looked_at_again() {
        let look = |taken: Option<&str>| Look {
            mine: Some(4),
            choices: vec![Choice {
                team: 6,
                name: "Williams".into(),
                taken: taken.map(str::to_owned),
            }],
            ..Look::default()
        };
        let mut join = Join {
            team: Some(6),
            addons: vec![addon("a")],
            asked_again: true,
            ..Join::default()
        };
        join.took_again(look(None), Vec::new());
        assert_eq!(
            (join.team, join.addons.len(), join.asked_again),
            (Some(6), 0, false)
        );
        join.took_again(look(Some("Theo")), Vec::new());
        assert_eq!(join.team, Some(4), "someone took it meanwhile");
    }
}
