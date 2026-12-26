//! The box with the room's addons this computer still needs: a row for each with how far it is, in the join dialog
//! and on the room's page. The downloads belong to the page, so they go on while the dialog is closed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::game::GameId;
use swofty_core::games::f1_manager_24::multiplayer::{
    self as mp, AddonAt, Got, Look, MissingAddon, NotGot, Room,
};
use swofty_core::games::f1_manager_24::saves::game_running;
use swofty_i18n::{tr, trf, trn};

use super::fix::{kept_line, match_due};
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
/// How long the launcher waits to look again for a game that was open when it wanted to get the room's addons.
const LOOK_AGAIN: Duration = Duration::from_secs(5);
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
    /// The player clicked for it, so it may go in for a copy of their own.
    pub(super) clicked: bool,
    /// Where the copy it replaced is.
    pub(super) kept: Option<PathBuf>,
}

impl Row {
    pub(super) fn new(addon: &MissingAddon, state: State) -> Self {
        Self {
            addon: addon.clone(),
            name: None,
            size: None,
            state,
            clicked: false,
            kept: None,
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
            Got::Kept(at) => self.kept = Some(at),
        }
    }

    /// Whether the player's own copy stayed for it.
    fn own(&self) -> bool {
        matches!(self.state, State::Failed(NotGot::Own(_)))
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

/// The addons the launcher gets by itself for a room.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wanted {
    /// The room and the addons it plays with. They are got by themselves once for each.
    key: String,
    /// The ones that aren't here at the room's versions.
    lacks: Vec<MissingAddon>,
}

impl Wanted {
    /// What the launcher gets by itself now: for the room in the join `dialog`, or else for the `room` this launcher is
    /// in. None unless the player has that `on`.
    fn now(on: bool, dialog: Option<&Dialog>, room: Option<&Room>, missing: &[MissingAddon]) -> Option<Self> {
        match dialog.filter(|_| on) {
            Some(Dialog::Join(j)) => Self::of_look(j.look.as_ref()?, &j.addons),
            _ => Self::of_room(room.filter(|_| on)?, missing),
        }
    }

    /// What the `room` this launcher is in wants, of whose addons `missing` aren't here. A host's newer ones may be about
    /// to become the room's, so the host picks between Get and Update room addons.
    pub(super) fn of_room(room: &Room, missing: &[MissingAddon]) -> Option<Self> {
        let set = room
            .played_set()
            .iter()
            .map(|a| format!("{}@{}", a.id, a.version));
        room.room_addons.then(|| Self {
            key: format!("in {}: {}", room.code, set.collect::<Vec<_>>().join(" ")),
            lacks: missing
                .iter()
                .filter(|a| !(room.host && a.newer_here()))
                .cloned()
                .collect(),
        })
    }

    /// What the room in the join dialog wants. None when something else keeps the player out of it, so nothing here
    /// changes for a room that can't be joined.
    pub(super) fn of_look(look: &Look, addons: &[MissingAddon]) -> Option<Self> {
        let lacks = addons.iter().map(|a| format!("{}@{}", a.id, a.version));
        (look.room_addons && other_problems(look, addons).is_empty()).then(|| Self {
            key: format!("to {}: {}", look.code, lacks.collect::<Vec<_>>().join(" ")),
            lacks: addons.to_vec(),
        })
    }
}

/// Which rooms' addons the launcher got by itself.
#[derive(Debug, Default)]
pub(super) struct Auto {
    got_for: Option<String>,
    /// It looks for a running game before it gets any.
    looking: bool,
    /// When it last found one.
    game_open: Option<Instant>,
}

impl Auto {
    /// Whether the addons of `wanted` are to be got now, unless something `waits`. A room nothing is missing for counts
    /// as got, so an addon the player changes later in that room is left as they made it.
    pub(super) fn due(&mut self, wanted: &Wanted, waits: bool) -> bool {
        if wanted.lacks.is_empty() {
            self.got_for = Some(wanted.key.clone());
            return false;
        }
        let holds = waits || self.looking || self.game_open.is_some_and(|t| t.elapsed() < LOOK_AGAIN);
        match_due(Some(&wanted.key), self.got_for.as_deref(), holds)
    }

    fn got(&mut self, wanted: &Wanted) {
        self.got_for = Some(wanted.key.clone());
    }

    /// Whether Play gets the addons of `wanted` first. The ones that `failed` are up to the player, and so are the ones
    /// a `host` changed after the launcher got them: they may be about to become the room's.
    pub(super) fn before_play(&self, wanted: &Wanted, host: bool, failed: bool) -> bool {
        let changed = host && self.got_for.as_ref() == Some(&wanted.key);
        !wanted.lacks.is_empty() && !failed && !changed
    }
}

/// Whether `room` keeps the addon `id` at its own version.
pub(super) fn keeps(room: &Room, id: &str) -> bool {
    room.played_set().iter().any(|a| a.id == id)
}

/// The room addons on their way here.
#[derive(Default)]
pub(crate) struct Getting {
    rows: Rows,
    auto: Auto,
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

    /// Adds `wanted` to what is got: new ones wait, failed ones wait again, the others go on as they are. Only the ones
    /// the player `clicked` for go in for a copy of their own.
    pub(super) fn ask(&mut self, wanted: &[MissingAddon], clicked: bool) {
        let mut rows = lock(&self.rows);
        for addon in wanted {
            match rows.iter_mut().find(|r| r.is(addon)) {
                Some(row) if matches!(row.state, State::Failed(_)) => {
                    row.state = State::Waiting;
                    row.clicked = clicked;
                }
                Some(row) => row.clicked |= clicked,
                None => rows.push(Row {
                    clicked,
                    ..Row::new(addon, State::Waiting)
                }),
            }
        }
    }

    /// Asks for the addons of `wanted` without the player's click.
    fn ask_by_itself(&mut self, wanted: &Wanted) {
        self.auto.got(wanted);
        self.ask(&wanted.lacks, false);
    }

    /// The addons whose old copies were kept since it was last asked, by id, and where each copy is.
    fn take_kept(&self) -> Vec<(String, PathBuf)> {
        let mut rows = lock(&self.rows);
        rows.iter_mut()
            .filter_map(|r| Some((r.addon.id.clone(), r.kept.take()?)))
            .collect()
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

    fn failed(&self, wanted: &[MissingAddon]) -> bool {
        let failed = |r: &Row| matches!(r.state, State::Failed(_));
        self.shown(wanted).iter().any(failed)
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

/// Gets the waiting `rows` one after the other with `get`, which hears whether the player clicked for it. One that fails
/// doesn't stop the ones after it.
pub(super) fn work(
    rows: &Mutex<Vec<Row>>,
    get: impl Fn(&MissingAddon, bool, &dyn Fn(Got)) -> Result<(), NotGot>,
) {
    loop {
        let next = lock(rows)
            .iter_mut()
            .find(|r| r.state == State::Waiting)
            .map(|r| {
                r.state = State::Downloading(0);
                (r.addon.clone(), r.clicked)
            });
        let Some((addon, clicked)) = next else { return };
        let set = |change: &dyn Fn(&mut Row)| {
            if let Some(row) = lock(rows).iter_mut().find(|r| r.is(&addon)) {
                change(row);
            }
        };
        let ended = match get(&addon, clicked, &|got| set(&|row| row.heard(got.clone()))) {
            Ok(()) => State::Ready,
            Err(why) => State::Failed(why),
        };
        set(&|row| row.state = ended.clone());
    }
}

/// Gets `addon` and writes how it went to the log.
fn get(
    root: &Path,
    token: Option<&str>,
    addon: &MissingAddon,
    clicked: bool,
    report: &dyn Fn(Got),
) -> Result<(), NotGot> {
    let got = mp::get_room_addon(root, token, addon, clicked, report);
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

/// Why the addon's `version` didn't come, for the player. Only in a `private` room is the host's file the way to one the
/// registry doesn't have.
pub(super) fn reason(why: &NotGot, version: &str, private: bool) -> String {
    let says = match why {
        NotGot::Offline(_) => tr("The download broke off. Check your connection."),
        NotGot::Unlisted(_) if private => {
            return trf!(
                "{version} isn't in the Addon Browser. Ask the host for their file: everyone needs the same one.",
                version = version
            );
        }
        NotGot::Unlisted(_) => {
            tr("This version is no longer offered. Ask the host to update the room's addons.")
        }
        NotGot::Own(_) => tr("Your own copy stays. Get room addons replaces it with the room's version."),
        NotGot::DiskFull(_) => tr("There isn't enough free space on the disk."),
        NotGot::Failed(_) => tr("It couldn't be installed."),
    };
    says.to_owned()
}

/// What the button that asks for the failed ones of `rows` again says. In a `private` room one the registry doesn't have
/// comes from the host, so the launcher then checks whether the player installed it.
fn again(rows: &[Row], private: bool) -> &'static str {
    let failed: Vec<&Row> = rows
        .iter()
        .filter(|r| matches!(r.state, State::Failed(_)) && !r.own())
        .collect();
    let unlisted = |r: &&Row| matches!(r.state, State::Failed(NotGot::Unlisted(_)));
    match failed.as_slice() {
        all if private && !all.is_empty() && all.iter().all(unlisted) => tr("Check again"),
        [_, _, ..] => tr("Try all again"),
        _ => tr("Try again"),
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
            self.manager.getting.ask(&listed, true);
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
                    this.manager.getting.ask(&missing, true);
                    this.manager_addons_start(cx);
                }
                Err(e) => this.manager.error = Some(e),
            },
            cx,
        );
    }

    /// What the launcher gets by itself now ([`Wanted::now`]).
    fn manager_wanted(&self) -> Option<Wanted> {
        let m = &self.manager;
        let room = m.view.room.as_ref();
        Wanted::now(self.prefs.room_addons_auto, m.dialog.as_ref(), room, &m.missing)
    }

    /// Whether the addons here stay as they are for now: the game runs, another launcher has the room, or something
    /// else is installed or done.
    fn manager_addons_wait(&self) -> bool {
        let m = &self.manager;
        self.manager_running()
            || m.view.other.is_some()
            || m.working.is_some()
            || m.getting.running
            || self.installing_addons()
            || self.data_move_locked()
    }

    /// Gets the room's addons at the room's versions by itself, once for each room and set, while the game is closed.
    /// One that fails waits for the button.
    pub(super) fn manager_addons_auto(&mut self, cx: &mut Context<Self>) {
        let Some(wanted) = self.manager_wanted() else {
            self.manager.getting.auto.got_for = None;
            return;
        };
        let waits = self.manager_addons_wait();
        if self.manager.getting.auto.due(&wanted, waits) {
            self.manager_addons_look(wanted, false, cx);
        }
    }

    /// Gets the addons of `wanted` unless the game is open, also one the launcher didn't start. When Play `asked`, the
    /// player hears that the game has to be closed.
    fn manager_addons_look(&mut self, wanted: Wanted, asked: bool, cx: &mut Context<Self>) {
        self.manager.getting.auto.looking = true;
        cx.spawn(async move |this, cx| {
            let open = cx.background_executor().spawn(async { game_running() }).await;
            this.update(cx, |this, cx| {
                let auto = &mut this.manager.getting.auto;
                auto.looking = false;
                auto.game_open = open.then(Instant::now);
                let same = this.manager_wanted().as_ref() == Some(&wanted);
                if !open && same && !this.manager_addons_wait() {
                    this.manager_addons_get(&wanted, cx);
                    if asked {
                        this.manager_addons_say(cx);
                    }
                }
                if open && asked {
                    post(Notification::warning(tr("Close F1 Manager 2024 first")), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn manager_addons_get(&mut self, wanted: &Wanted, cx: &mut Context<Self>) {
        let names: Vec<String> = wanted
            .lacks
            .iter()
            .map(|a| match &a.have {
                Some(have) => format!("{} {have} -> {}", a.id, a.version),
                None => format!("{} {}", a.id, a.version),
            })
            .collect();
        note(&format!(
            "multiplayer: F1 Manager 2024: room addons: getting {} by itself",
            names.join(", ")
        ));
        self.manager.getting.ask_by_itself(wanted);
        self.manager_addons_start(cx);
    }

    /// Whether Play waits for the room's addons, which it gets first; says so.
    pub(super) fn manager_addons_first(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.manager.getting.running && !self.manager.getting.auto.looking {
            let host = self.manager.view.room.as_ref().is_some_and(|r| r.host);
            let Some(wanted) = self.manager_wanted() else {
                return false;
            };
            let getting = &self.manager.getting;
            let failed = getting.failed(&wanted.lacks);
            if !getting.auto.before_play(&wanted, host, failed) || self.manager_addons_wait() {
                return false;
            }
            self.manager_addons_look(wanted, true, cx);
            return true;
        }
        self.manager_addons_say(cx);
        true
    }

    fn manager_addons_say(&self, cx: &mut Context<Self>) {
        post(
            Notification::info(tr(
                "The room's addons are being installed. Press Play again when they are here.",
            )),
            cx,
        );
    }

    /// Whether the room this launcher is in keeps the addon `id` at its own version, so its update waits until the
    /// player leaves the room: the launcher would only put the room's version back.
    pub(crate) fn manager_room_keeps(&self, id: &str) -> bool {
        let room = self.manager.view.room.as_ref();
        self.prefs.room_addons_auto && room.is_some_and(|r| keeps(r, id))
    }

    /// [`Self::manager_room_keeps`] for the addon's own Update: a host still has it, because "Update room addons" makes
    /// the version they have the room's.
    pub(crate) fn manager_room_holds(&self, id: &str) -> bool {
        self.manager_room_keeps(id) && !self.manager.view.room.as_ref().is_some_and(can_update_addons)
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
                    work(&rows, |addon, clicked, report| {
                        get(&root, token.as_deref(), addon, clicked, report)
                    });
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
        self.manager_addons_kept(cx);
        self.manager_addons_own(cx);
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

    /// Says once where the copies are that the room's versions replaced.
    fn manager_addons_kept(&mut self, cx: &mut Context<Self>) {
        let mut kept = self.manager.getting.take_kept();
        for (id, _) in &mut kept {
            if let Some(name) = self.manager_addon_name(id) {
                *id = name;
            }
        }
        if let Some(line) = kept_line(&kept) {
            post(Notification::info(line), cx);
        }
    }

    /// Names the addons the player has a copy of their own of, which only their click replaces.
    fn manager_addons_own(&self, cx: &mut Context<Self>) {
        let m = &self.manager;
        let wanted = match &m.dialog {
            Some(Dialog::Join(j)) => &j.addons,
            _ => &m.missing,
        };
        let own: Vec<String> = m
            .getting
            .shown(wanted)
            .into_iter()
            .filter(Row::own)
            .map(|r| {
                let name = self.manager_addon_name(&r.addon.id);
                name.unwrap_or(r.addon.id)
            })
            .collect();
        if !own.is_empty() {
            post(
                Notification::info(trf!(
                    "The launcher left your own copy of {addons} as it is. Get room addons on the Multiplayer page replaces it with the room's version.",
                    addons = own.join(", ")
                )),
                cx,
            );
        }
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
        let private = self.manager.view.room.as_ref().is_some_and(|r| r.private);
        let rows = self.manager_addons_rows(&self.manager.missing, update, private, p, cx);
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

    /// The addons `wanted` for the room in the join dialog, a row for each. None without one.
    pub(super) fn manager_addons_box(
        &self,
        wanted: &[MissingAddon],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let private = match &self.manager.dialog {
            Some(Dialog::Join(j)) => j.look.as_ref().is_some_and(|l| l.private),
            _ => false,
        };
        self.manager_addons_rows(wanted, None, private, p, cx)
    }

    /// [`Self::manager_addons_box`] for a room that is `private` or not, with the host's `update` beside its button.
    fn manager_addons_rows(
        &self,
        wanted: &[MissingAddon],
        update: Option<Button>,
        private: bool,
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
        let own = rows.iter().filter(|r| r.own()).count();
        let failed = rows
            .iter()
            .filter(|r| matches!(r.state, State::Failed(_)) && !r.own())
            .count();
        let idle = rows.iter().any(|r| r.state == State::Idle);
        let sizes: Option<u64> = rows.iter().map(|r| r.size).sum();
        let part = total(&rows);
        let line = match sizes.filter(|s| *s > 0) {
            Some(size) if ready + failed + own < rows.len() && !idle => trf!(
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
        let action = if idle || own > 0 {
            Some(
                main(tr("Get room addons"))
                    .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
            )
        } else if ready == rows.len()
            && matches!(&self.manager.dialog, Some(Dialog::Join(j)) if j.asked_again)
        {
            Some(main(tr("Try again")).on_click(cx.listener(|this, _, _, cx| this.manager_look_again(cx))))
        } else if failed > 0 {
            Some(
                main(again(&rows, private))
                    .on_click(cx.listener(|this, _, _, cx| this.manager_get_room_addons(cx))),
            )
        } else {
            None
        };
        let count = rows.len();
        let list = v_flex().id("f1m-mp-addon-list").w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, row)| self.manager_addon_row(i, row, private, p, cx)),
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

    fn manager_addon_row(
        &self,
        i: usize,
        row: &Row,
        private: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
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
                let says = reason(why, &addon.version, private);
                let tip = SharedString::from(format!("{says}\n{}", why.detail()));
                small(says, if row.own() { p.warning } else { p.error })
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
            State::Failed(NotGot::Own(_)) => None,
            State::Failed(_) => {
                let addon = addon.clone();
                Some(
                    Button::new(("f1m-mp-addon-again", i))
                        .outline()
                        .tap_xs()
                        .label(again(std::slice::from_ref(row), private))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.manager.getting.ask(std::slice::from_ref(&addon), true);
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
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Instant;

    use swofty_core::games::f1_manager_24::multiplayer::{
        AddonAt, Choice, Got, Look, MissingAddon, NotGot, Room,
    };

    use super::{
        Dialog, Getting, Installed, Join, LOOK_AGAIN, Row, State, Wanted, again, host_lacks, keeps, lock,
        other_problems, reason, rows_in_view, season_dropped, total, update_refused, work,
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
        getting.ask(&wanted, true);
        let why = NotGot::Offline("reset".into());
        work(&getting.rows, |a, _, report| {
            report(found(100));
            match a.id.as_str() {
                "b" => Err(why.clone()),
                _ => Ok(()),
            }
        });
        let failed = State::Failed(why);
        assert_eq!(states(&getting, &wanted), [State::Ready, failed, State::Ready]);
        assert!(!getting.all_ready(&wanted));

        getting.ask(&wanted[1..2], true);
        assert_eq!(
            states(&getting, &wanted),
            [State::Ready, State::Waiting, State::Ready]
        );
        let tried = Mutex::new(Vec::new());
        work(&getting.rows, |a, _, _| {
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
        getting.ask(&wanted, true);
        getting.running = true;
        lock(&getting.rows)[0].heard(found(100));
        lock(&getting.rows)[0].heard(Got::Bytes(40));
        // What a look does before it shows its room.
        getting.settle();
        assert_eq!(
            states(&getting, &wanted),
            [State::Downloading(40), State::Waiting]
        );
        getting.ask(&wanted, true);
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

    fn at(id: &str, version: &str) -> AddonAt {
        AddonAt {
            id: id.into(),
            version: version.into(),
        }
    }

    fn room(host: bool, set: &[AddonAt]) -> Room {
        Room {
            code: "F1-ABC123".into(),
            host,
            addons: set.to_vec(),
            room_addons: true,
            ..Room::default()
        }
    }

    /// A player's computer in a room, and what the registry offers.
    struct Player {
        room: Room,
        here: BTreeMap<String, String>,
        registry: Vec<AddonAt>,
        /// The addons here that aren't the registry's.
        own: Vec<String>,
        getting: Getting,
        /// Every addon the registry was asked for.
        asked: Mutex<Vec<String>>,
    }

    impl Player {
        fn new(host: bool, set: &[AddonAt], here: &[(&str, &str)]) -> Self {
            Self {
                room: room(host, set),
                here: here.iter().map(|(i, v)| ((*i).into(), (*v).into())).collect(),
                registry: set.to_vec(),
                own: Vec::new(),
                getting: Getting::default(),
                asked: Mutex::default(),
            }
        }

        fn lacks(&self) -> Vec<MissingAddon> {
            self.room
                .played_set()
                .iter()
                .filter(|a| self.here.get(&a.id) != Some(&a.version))
                .map(|a| MissingAddon {
                    id: a.id.clone(),
                    version: a.version.clone(),
                    have: self.here.get(&a.id).cloned(),
                })
                .collect()
        }

        fn wanted(&self) -> Wanted {
            Wanted::of_room(&self.room, &self.lacks()).unwrap()
        }

        /// What the launcher gets by itself, or what the button does when the player `clicked` it.
        fn get(&mut self, clicked: bool) {
            let wanted = self.wanted();
            match clicked {
                true => self.getting.ask(&self.lacks(), true),
                false => self.getting.ask_by_itself(&wanted),
            }
            work(&self.getting.rows, |a, clicked, _| {
                self.asked.lock().unwrap().push(a.id.clone());
                if self.own.contains(&a.id) && !clicked {
                    return Err(NotGot::Own("not the registry's".into()));
                }
                match self
                    .registry
                    .iter()
                    .any(|r| r.id == a.id && r.version == a.version)
                {
                    true => Ok(()),
                    false => Err(NotGot::Unlisted("HTTP 404".into())),
                }
            });
            for row in lock(&self.getting.rows)
                .iter()
                .filter(|r| r.state == State::Ready)
            {
                self.here.insert(row.addon.id.clone(), row.addon.version.clone());
            }
            self.getting.settle();
        }

        /// One second of the launcher, and whether it got something by itself.
        fn tick(&mut self, waits: bool) -> bool {
            let wanted = self.wanted();
            let due = self.getting.auto.due(&wanted, waits);
            if due {
                self.get(false);
            }
            due
        }

        /// Whether Play gets the addons first.
        fn play(&self) -> bool {
            let wanted = self.wanted();
            let failed = self.getting.failed(&wanted.lacks);
            self.getting.auto.before_play(&wanted, self.room.host, failed)
        }

        fn has(&self, id: &str) -> Option<&str> {
            self.here.get(id).map(String::as_str)
        }
    }

    #[test]
    fn a_host_or_guest_gets_the_rooms_addons_by_itself_once() {
        let set = [at("a.season", "1.2.0"), at("b.look", "1.0.0")];
        for (who, host, season) in [
            ("host", true, "1.1.0"),
            ("guest", false, "1.1.0"),
            ("guest", false, "1.3.0"),
        ] {
            let here = [("a.season", season), ("b.look", "1.0.0"), ("own.hud", "4.0.0")];
            let mut player = Player::new(host, &set, &here);
            assert!(player.tick(false), "{who}");
            assert_eq!(player.has("a.season"), Some("1.2.0"), "{who}");
            assert_eq!(player.has("own.hud"), Some("4.0.0"), "{who}: not the room's");
            assert_eq!(
                *player.asked.lock().unwrap(),
                ["a.season"],
                "{who}: only what lacks"
            );
            assert!(
                (0..100).all(|_| !player.tick(false)),
                "{who}: nothing left to get"
            );
            assert!(!player.play(), "{who}: Play starts the game");
        }
    }

    #[test]
    fn a_host_keeps_a_newer_version_and_picks_what_the_room_plays_with() {
        let set = [
            at("a.season", "1.2.0"),
            at("b.look", "1.10.0"),
            at("c.cars", "2.0.0"),
        ];
        let mut host = Player::new(true, &set, &[("a.season", "1.3.0"), ("b.look", "1.9.0")]);
        assert!(host.tick(false), "the older and the missing one");
        assert_eq!(host.has("a.season"), Some("1.3.0"), "the newer one stays");
        assert_eq!(host.has("b.look"), Some("1.10.0"));
        assert_eq!(host.has("c.cars"), Some("2.0.0"));
        assert!((0..100).all(|_| !host.tick(false)));
        assert!(!host.play(), "Play names the choice, as before");
        assert_eq!(
            states(&host.getting, &host.lacks()),
            [State::Idle],
            "with Get room addons"
        );
        host.get(true);
        assert_eq!(host.has("a.season"), Some("1.2.0"), "the button");
    }

    #[test]
    fn the_player_hears_once_where_a_replaced_copy_is() {
        let mut getting = Getting::default();
        getting.ask(&[addon("a"), addon("b")], false);
        work(&getting.rows, |a, _, report| {
            if a.id == "a" {
                report(Got::Kept("kept/a".into()));
            }
            Ok(())
        });
        assert!(getting.all_ready(&[addon("a"), addon("b")]));
        assert_eq!(getting.take_kept(), [("a".to_owned(), PathBuf::from("kept/a"))]);
        assert!(getting.take_kept().is_empty());
    }

    #[test]
    fn an_own_copy_stays_until_the_player_clicks() {
        let set = [at("a.season", "1.2.0"), at("b.look", "1.0.0")];
        for played in [false, true] {
            let mut guest = Player::new(false, &set, &[("a.season", "1.1.5")]);
            guest.own.push("a.season".into());
            match played {
                true => {
                    assert!(guest.play(), "Play gets them first");
                    guest.get(false);
                }
                false => assert!(guest.tick(false)),
            }
            assert_eq!(guest.has("a.season"), Some("1.1.5"), "the player's own");
            assert_eq!(guest.has("b.look"), Some("1.0.0"), "the other one still came");
            let rows = guest.getting.shown(&guest.lacks());
            assert!(rows.len() == 1 && rows[0].own() && rows[0].addon.id == "a.season");
            assert!((0..100).all(|_| !guest.tick(false)));
            assert!(
                !guest.play(),
                "Play says what is missing and doesn't go round in circles"
            );
            guest.get(true);
            assert_eq!(guest.has("a.season"), Some("1.2.0"), "the click");
        }
    }

    #[test]
    fn a_host_and_a_guest_who_are_both_older_or_newer_end_on_the_same_versions() {
        let set = [
            at("a.season", "1.2.0"),
            at("b.look", "1.0.0"),
            at("c.cars", "2.0.0"),
        ];
        let mut host = Player::new(true, &set, &[("a.season", "1.1.0"), ("b.look", "0.9.0")]);
        let mut guest = Player::new(false, &set, &[("a.season", "1.4.0"), ("c.cars", "2.0.0")]);
        assert!(host.tick(false) && guest.tick(false));
        assert_eq!(host.here, guest.here);
        assert!(host.wanted().lacks.is_empty());
        assert!(!host.tick(false) && !guest.tick(false));
    }

    #[test]
    fn an_addon_that_fails_or_is_not_in_the_registry_waits_for_the_button() {
        let set = [at("a.season", "1.2.0"), at("own.cars", "1.0.0")];
        let mut guest = Player::new(false, &set, &[("a.season", "1.3.0")]);
        guest.registry.pop();
        assert!(guest.tick(false));
        assert_eq!(guest.has("a.season"), Some("1.2.0"), "the other one still came");
        assert_eq!(guest.has("own.cars"), None);
        let lacks = guest.wanted().lacks;
        assert!(matches!(
            guest.getting.shown(&lacks)[0].state,
            State::Failed(NotGot::Unlisted(_))
        ));
        assert!((0..100).all(|_| !guest.tick(false)), "not tried again by itself");
        assert!(!guest.play(), "Play says what is missing, as before");
        assert_eq!(guest.asked.lock().unwrap().len(), 2);

        guest.registry.push(at("own.cars", "1.0.0"));
        guest.get(true);
        assert_eq!(guest.has("own.cars"), Some("1.0.0"), "the button");
    }

    #[test]
    fn an_addon_only_the_host_has_says_so_and_is_there_once_the_player_installed_it() {
        let set = [at("own.cars", "1.0.0")];
        let mut guest = Player::new(false, &set, &[]);
        guest.registry.clear();
        assert!(guest.tick(false));
        let lacks = guest.wanted().lacks;
        let rows = guest.getting.shown(&lacks);
        assert_eq!(again(&rows, true), "Check again");
        assert_eq!(again(&rows, false), "Try again");
        let State::Failed(why) = &rows[0].state else {
            panic!("{:?}", rows[0].state);
        };
        assert_eq!(
            reason(why, "1.0.0", true),
            "1.0.0 isn't in the Addon Browser. Ask the host for their file: everyone needs the same one."
        );
        assert_eq!(
            reason(why, "1.0.0", false),
            "This version is no longer offered. Ask the host to update the room's addons.",
            "nobody is sent to a stranger for a file"
        );
        let read = |doc: serde_json::Value| {
            let room: Room = serde_json::from_value(doc.clone()).unwrap();
            let look: Look = serde_json::from_value(doc).unwrap();
            (room.private, look.private)
        };
        assert_eq!(read(serde_json::json!({ "private": true })), (true, true));
        assert_eq!(
            read(serde_json::json!({ "public": false })),
            (false, false),
            "an older module"
        );
        guest.here.insert("own.cars".into(), "1.0.0".into());
        assert!(guest.lacks().is_empty() && !guest.tick(false));

        let failed = |why| Row::new(&addon("a.cars"), State::Failed(why));
        let offline = || failed(NotGot::Offline("down".into()));
        let unlisted = || failed(NotGot::Unlisted("HTTP 404".into()));
        assert_eq!(again(&[offline()], true), "Try again");
        assert_eq!(again(&[offline(), unlisted()], true), "Try all again");
        assert_eq!(again(&[unlisted(), unlisted()], true), "Check again");
    }

    #[test]
    fn a_new_set_is_got_after_an_older_one_failed() {
        let mut guest = Player::new(false, &[at("a.cars", "1.0.0")], &[]);
        guest.registry.clear();
        assert!(guest.tick(false) && !guest.tick(false));
        guest.room.addons = vec![at("a.cars", "1.1.0")];
        guest.registry = guest.room.addons.clone();
        assert!(guest.tick(false));
        assert_eq!(guest.has("a.cars"), Some("1.1.0"));
    }

    #[test]
    fn nothing_is_got_while_the_game_is_open_or_something_else_is_installed() {
        let mut guest = Player::new(false, &[at("a.season", "1.2.0")], &[("a.season", "1.3.0")]);
        assert!((0..100).all(|_| !guest.tick(true)));
        assert_eq!(guest.has("a.season"), Some("1.3.0"));
        assert!(guest.asked.lock().unwrap().is_empty());

        guest.getting.auto.looking = true;
        assert!(!guest.tick(false), "it looks for the game");
        guest.getting.auto.looking = false;
        guest.getting.auto.game_open = Some(Instant::now());
        assert!(!guest.tick(false), "it found the game");
        guest.getting.auto.game_open = Instant::now().checked_sub(LOOK_AGAIN);
        assert!(guest.tick(false), "once it is closed");
        assert_eq!(guest.has("a.season"), Some("1.2.0"));
    }

    #[test]
    fn an_addon_changed_in_the_room_is_left_until_play() {
        let set = [at("a.season", "1.2.0")];
        for host in [true, false] {
            let mut player = Player::new(host, &set, &[("a.season", "1.2.0")]);
            assert!(!player.tick(false), "nothing is missing");
            player.here.insert("a.season".into(), "1.1.0".into());
            assert!((0..100).all(|_| !player.tick(false)), "no tug of war");
            assert_eq!(
                player.play(),
                !host,
                "a host picks between Get and Update room addons"
            );
        }
        let mut host = Player::new(true, &set, &[("a.season", "1.1.0")]);
        host.tick(true);
        assert!(host.play(), "the launcher hadn't got them yet");
    }

    #[test]
    fn only_a_room_the_player_can_join_changes_their_addons_before_they_join() {
        let addons = "get the room's addons first (Get room addons), at the room's versions: a 1.2.12";
        let build = "your F1 Manager 2024 is build 1 and the host's is build 2";
        let look = |problems: &[&str]| Look {
            code: "F1-ABC123".into(),
            room_addons: true,
            problems: problems.iter().map(|p| (*p).to_owned()).collect(),
            ..Look::default()
        };
        let lacks = [addon("a")];
        let wanted = Wanted::of_look(&look(&[addons]), &lacks).unwrap();
        assert_eq!(wanted.lacks, lacks);
        assert!(Getting::default().auto.due(&wanted, false));
        assert_eq!(Wanted::of_look(&look(&[addons, build]), &lacks), None);
        let old = Look {
            room_addons: false,
            ..look(&[addons])
        };
        assert_eq!(
            Wanted::of_look(&old, &lacks),
            None,
            "a module that can't say them"
        );
    }

    #[test]
    fn turned_off_the_launcher_gets_nothing_by_itself() {
        let room = room(false, &[at("a", "1.2.12")]);
        let lacks = [addon("a")];
        let join = Dialog::Join(Join {
            look: Some(Look {
                code: "F1-DEF456".into(),
                room_addons: true,
                ..Look::default()
            }),
            addons: lacks.to_vec(),
            ..Join::default()
        });
        let wanted = |on, dialog| Wanted::now(on, dialog, Some(&room), &lacks).map(|w| w.key);
        assert_eq!(wanted(true, None).as_deref(), Some("in F1-ABC123: a@1.2.12"));
        assert_eq!(
            wanted(true, Some(&join)).as_deref(),
            Some("to F1-DEF456: a@1.2.12")
        );
        assert_eq!(wanted(false, None), None);
        assert_eq!(wanted(false, Some(&join)), None);
        let looking = Dialog::Join(Join::default());
        assert_eq!(wanted(true, Some(&looking)), None, "no room is found yet");
    }

    #[test]
    fn a_room_keeps_only_the_addons_it_plays_with() {
        let mut room = room(false, &[at("a.season", "1.2.0")]);
        assert!(keeps(&room, "a.season"));
        assert!(!keeps(&room, "own.hud"));
        room.room_addons = false;
        assert!(!keeps(&room, "a.season"), "a module that keeps no set");
        assert_eq!(Wanted::of_room(&room, &[]), None);
    }
}
