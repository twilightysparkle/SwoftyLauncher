use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::notices::{Notification, Notify};
use crate::ui::scale::{font_px, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use semver::Version;
use swofty_core::online::server::design::{self, Invite};
use swofty_core::platform::app_control::Block;
use swofty_core::platform::run_as_admin;
use swofty_core::store::Store;
use swofty_core::updates::managed;
use swofty_core::updates::release::{self as update, Channel, Install, Release};
use swofty_core::updates::updater::{self, Catalog, Gate, Part, Phase, Plan, Ran, Track};

use crate::features::sections::{Reporter, Shared};
use crate::shell::games::SideState;
use crate::shell::host::{Host, Hosted};
use crate::shell::play_bar::link;
use crate::shell::{PlayState, Shell};
use crate::ui::theme::Palette;
use swofty_i18n::{tr, trf};

const TICK: Duration = Duration::from_secs(5);
const RESTART_DELAY: Duration = Duration::from_millis(1500);
pub(crate) const BUILDING: &str =
    "Swofty is still building your mods. Update when it finishes, or cancel the build.";
pub const BUTTON_WIDTH: f32 = 204.;
/// The width of Update where it stands beside Play instead of in its place, and of just its icon in a short bar.
pub(crate) const BESIDE_WIDTH: f32 = 108.;
pub(crate) const BESIDE_ICON_WIDTH: f32 = 38.;
const MOVE_DOCS: &str = "https://launcher.swofty.net/guide/installation#moving-your-addons-and-saves";
/// How often the launcher asks the server who tries the redesign, and how soon again after the ask failed.
const TRIAL_EVERY: u64 = 600;
const TRIAL_RETRY: u64 = 120;

pub struct Updates {
    pub copy: Result<Install, String>,
    pub launcher: Track,
    pub addon: Catalog,
    pub addon_installed: Option<Version>,
    pub phase: Phase,
    pub checking: bool,
    pub adding: bool,
    pub progress: Option<(f32, String)>,
    pub restarting: Vec<(Part, Version)>,
    pub restarts: bool,
    pub expected: Option<String>,
    pub held: Option<String>,
    pub followed_up: bool,
    pub blocked_logged: Option<Version>,
    /// The line of builds the launcher follows: the one it was built for until the server says otherwise.
    pub line: Channel,
    pub trial: Trial,
    /// The player asked to change lines now, so the update runs as soon as the check finds it.
    pub switch_now: bool,
}

/// The server's last word on the redesign trial, and when to ask again.
#[derive(Default)]
pub struct Trial {
    pub invite: Option<Invite>,
    pub ask_at: u64,
    pub asking: bool,
    /// The session the last answer was for; signing in or out asks again.
    pub token: Option<String>,
    pub error: Option<String>,
}

impl Updates {
    pub fn new() -> Self {
        let copy = Install::current();
        if let Ok(i) = &copy
            && i.staging().exists()
        {
            let i = i.clone();
            std::thread::spawn(move || {
                for _ in 0..3 {
                    if i.cleanup() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            });
        }
        Self {
            copy,
            launcher: Track::default(),
            addon: Catalog::default(),
            addon_installed: None,
            phase: Phase::Idle,
            checking: false,
            adding: false,
            progress: None,
            restarting: Vec::new(),
            restarts: true,
            expected: std::env::var(updater::UPDATED_ENV).ok().filter(|v| !v.is_empty()),
            held: None,
            followed_up: false,
            blocked_logged: None,
            line: Channel::current(),
            trial: Trial::default(),
            switch_now: false,
        }
        .following(Channel::current())
    }

    fn following(mut self, line: Channel) -> Self {
        self.launcher.channel = Some(line);
        self
    }

    /// Follows `line` from the next check. Waits while an update installs or restarts.
    pub(crate) fn follow_line(&mut self, line: Channel) {
        if line == self.line || matches!(self.phase, Phase::Installing | Phase::Restarting) {
            return;
        }
        crate::app::app_log::note(&format!("update: following the {} builds", line.name()));
        self.line = line;
        self.launcher = Track {
            channel: Some(line),
            ..Track::default()
        };
        if self.phase != Phase::Idle {
            self.phase = Phase::Idle;
        }
    }

    /// The line the server's answer puts this install on; the current one while there is no answer.
    pub(crate) fn wanted_line(&self, old_design: bool, install: Option<&str>) -> Channel {
        if old_design {
            return Channel::Stable;
        }
        match self.trial.invite.as_ref().and_then(|i| i.includes(install)) {
            Some(true) => Channel::Design,
            Some(false) => Channel::Stable,
            None => self.line,
        }
    }

    /// The updates at the launcher's start, with a line in launcher-app.log on whether this copy can update
    /// itself.
    pub fn started() -> Self {
        let u = Self::new();
        crate::app::app_log::scrubbed(&updater::copy_line(&std::env::current_exe(), &u.copy));
        u
    }

    pub(crate) fn available_launcher(&self, current: &Version) -> Option<Version> {
        self.launcher.offer(Some(current))?.version()
    }

    fn launcher_offer(&self) -> Option<&Release> {
        self.copy
            .is_ok()
            .then(|| self.launcher.offer(Some(&update::current_build())))
            .flatten()
    }

    pub fn plan(&self) -> Plan {
        updater::plan(
            &self.addon,
            self.addon_installed.as_ref(),
            self.launcher_offer(),
            &update::current_version(),
            self.held.as_deref(),
        )
    }

    pub fn missing_addon(&self) -> Option<&Release> {
        self.addon.choose(&update::current_version(), None)
    }

    pub fn runs_from_release(&self) -> bool {
        !matches!(&self.copy, Err(reason) if reason.contains(NOT_RELEASE_FOLDER))
    }

    fn waiting_notice(&self) -> Option<String> {
        let target = self
            .launcher_offer()
            .and_then(Release::version)
            .map_or_else(update::current_version, |v| update::compat(&v));
        let c = self.addon.waiting(&target, self.addon_installed.as_ref())?;
        Some(trf!(
            "{addon} {version} needs Swofty Launcher {needs} and installs once that launcher is out. You have {current}.",
            addon = managed::NAME,
            version = c.version,
            needs = c.needs.as_ref()?,
            current = update::current_version()
        ))
    }

    pub(crate) fn knows_newer_launcher(&self) -> bool {
        self.available_launcher(&update::current_build()).is_some()
    }

    pub(crate) fn blocked_notice(&self) -> Option<(Version, String, &str)> {
        let reason = self.copy.as_ref().err()?;
        let version = self.available_launcher(&update::current_build())?;
        Some((version, self.launcher.tag.clone()?, reason.as_str()))
    }

    /// Puts a failed update back to one that waits, also for the next check.
    fn dismiss_failure(&mut self) {
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Idle;
            self.expected = None;
        }
    }

    pub(crate) fn gate(&self, busy: bool) -> Gate {
        updater::gate(&self.phase, !self.plan().is_empty(), busy)
    }

    /// Takes a finished check; comes back with the managed addon's release when it is missing and
    /// nothing else is running.
    fn took_check(&mut self, addon: Catalog, launcher: Track, installed: Option<Version>) -> Option<Release> {
        log_change(Part::Addon, &self.addon.latest.error, &addon.latest.error);
        log_change(Part::Addon, &self.addon.error, &addon.error);
        log_change(Part::Launcher, &self.launcher.error, &launcher.error);
        let launcher = match launcher.channel == self.launcher.channel {
            true => launcher,
            false => self.launcher.clone(),
        };
        (self.addon, self.launcher, self.addon_installed, self.checking) =
            (addon, launcher, installed, false);
        if self.phase == Phase::Idle
            && let Some(offer) = self.launcher_offer()
            && self.expected.as_deref() == Some(offer.tag_name.as_str())
            && let Some(text) = updater::did_not_take(self.expected.as_deref(), &update::current_build())
        {
            crate::app::app_log::note(&format!("update: {text}"));
            self.phase = Phase::Failed(text);
        }
        let blocked = self
            .blocked_notice()
            .map(|(version, _, reason)| (updater::blocked_line(&version, reason), version));
        if let Some((line, version)) = blocked
            && self.blocked_logged.as_ref() != Some(&version)
        {
            crate::app::app_log::scrubbed(&line);
            self.blocked_logged = Some(version);
        }
        if self.addon_installed.is_none() && !self.adding && self.phase == Phase::Idle {
            return self.missing_addon().cloned();
        }
        None
    }

    /// The plan to run on its own after a launcher update restarted, once, when nothing holds it.
    fn follow_up(&mut self, busy: bool) -> Option<Plan> {
        let plan = self.plan();
        if self.followed_up
            || !updater::follow_up(self.expected.is_some(), &plan)
            || self.gate(busy) != Gate::Update
        {
            return None;
        }
        self.followed_up = true;
        Some(plan)
    }
}

fn log_change(part: Part, before: &Option<String>, after: &Option<String>) {
    if before != after
        && let Some(e) = after
    {
        eprintln!("swofty-launcher: {} update check: {e}", part.name());
        crate::app::app_log::note(&format!("update: {} update check: {e}", part.name()));
    }
}

fn blocked_text(version: &Version, reason: &str) -> String {
    trf!(
        "Swofty Launcher {version} is available. {reason}. You have {current}.",
        version = version,
        reason = crate::ui::format::capitalised(reason),
        current = update::current_build()
    )
}

pub(crate) const NOT_RELEASE_FOLDER: &str = "does not run from a release folder";

impl Shell {
    /// What takes the place of Play.
    pub(crate) fn update_gate(&self, state: &PlayState) -> Gate {
        updater::play_gate(self.install_gate(state), self.prefs.update_before_play)
    }

    /// Whether an update can install now, wherever its button stands.
    pub(crate) fn install_gate(&self, state: &PlayState) -> Gate {
        self.updates.gate(self.updates_held(state))
    }

    /// The gate of an update that shows beside Play: one to install or try again that the player lets wait.
    pub(crate) fn update_beside(&self, state: &PlayState) -> Option<Gate> {
        let gate = self.install_gate(state);
        (gate != self.update_gate(state)).then_some(gate)
    }

    /// The gate the line under the bar tells about: what takes the place of Play, or an update beside it that
    /// failed. Only a `quiet` line tells of that one, so it never hides what Play itself has to say.
    pub(crate) fn told_gate(&self, state: &PlayState, quiet: bool) -> Gate {
        told_gate(self.install_gate(state), self.prefs.update_before_play, quiet)
    }

    /// Whether F1 25, another game or the addon queue holds updates back.
    fn updates_held(&self, state: &PlayState) -> bool {
        update_held(state, self.updating_addons())
            || self.games.sides.iter().any(|s| side_holds_updates(s.state()))
    }

    pub(crate) fn start_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.play_state(), PlayState::Building) {
            window.notify(Notification::error(BUILDING), cx);
            return;
        }
        if matches!(
            self.play_state(),
            PlayState::Running | PlayState::Elsewhere(_) | PlayState::Launching | PlayState::Preparing
        ) {
            window.notify(Notification::error(tr("Close F1 25 before updating.")), cx);
            return;
        }
        let plan = self.updates.plan();
        if plan.is_empty() {
            return;
        }
        let task = Updates::run_plan(self, plan, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let ran = task.await;
            this.update_in(cx, |s, window, cx| {
                if let Some(e) = Updates::finish(s, ran, cx) {
                    window.notify(Notification::error(e).title(tr("Update failed")), cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn play_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if plays_side(self.games.side().is_some()) {
            self.play_side(window, cx);
        } else {
            self.play(window, cx);
        }
    }

    fn retry_addon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.updates.held = None;
        self.updates.phase = Phase::Idle;
        self.start_updates(window, cx);
    }

    pub(crate) fn update_status(
        &self,
        gate: Gate,
        row: Div,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let dot = |c: Hsla| div().size(px(7.)).rounded_full().bg(c).flex_shrink_0();
        let text = |t: String| div().min_w_0().truncate().child(t);
        let u = &self.updates;
        match gate {
            Gate::Update => {
                let plan = u.plan();
                let changes: Vec<String> = plan
                    .versions()
                    .iter()
                    .map(|(part, v)| {
                        let from = match part {
                            Part::Addon => u.addon_installed.as_ref().map(ToString::to_string),
                            Part::Launcher => Some(update::current_build().to_string()),
                        };
                        match from {
                            Some(from) => format!("{} {from} → {v}", part.name()),
                            None => format!("{} {v}", part.name()),
                        }
                    })
                    .collect();
                let notes = plan.steps().first().map(|(_, r)| r.notes_url());
                let line = plan
                    .launcher
                    .as_ref()
                    .and_then(Release::version)
                    .map(|v| Channel::of(&v))
                    .filter(|line| *line != Channel::current());
                let changes = changes.join(" and ");
                let said = match line {
                    Some(Channel::Design) => trf!(
                        "You're one of the players trying the new launcher design: {changes}. The launcher restarts afterwards.",
                        changes = changes
                    ),
                    Some(Channel::Stable) => trf!(
                        "Going back to the old launcher design: {changes}. The launcher restarts afterwards.",
                        changes = changes
                    ),
                    None => trf!(
                        "Update required: {changes}. The launcher restarts afterwards.",
                        changes = changes
                    ),
                };
                Some(
                    row.child(dot(p.accent))
                        .child(text(said))
                        .when_some(notes, |d, notes| {
                            d.child(
                                link("update-notes", "Release notes", p)
                                    .flex_shrink_0()
                                    .on_click(move |_, _, cx| cx.open_url(&notes)),
                            )
                        }),
                )
            }
            Gate::Installing => Some(row.child(dot(p.warning)).child(text(match u.restarts {
                true => trf!(
                    "Updating {versions}. Keep the launcher open; it restarts when it's done.",
                    versions = updater::describe(&u.plan().versions())
                ),
                false => trf!(
                    "Updating {versions}.",
                    versions = updater::describe(&u.plan().versions())
                ),
            }))),
            Gate::Restarting => Some(row.child(dot(p.success)).child(text(trf!(
                "Updated {versions}. Restarting the launcher…",
                versions = updater::describe(&u.restarting)
            )))),
            Gate::Retry | Gate::Play => {
                let Phase::Failed(error) = &u.phase else {
                    return None;
                };
                if gate == Gate::Play && !u.plan().is_empty() {
                    return None;
                }
                let tip = SharedString::from(error.clone());
                Some(
                    row.text_color(p.error)
                        .child(Icon::new(IconName::CircleAlert).size(px(16.)))
                        .child(
                            div()
                                .id("update-failed")
                                .min_w_0()
                                .truncate()
                                .child(error.clone())
                                .tooltip(move |window, cx| {
                                    let tip = tip.clone();
                                    Tooltip::element(move |_, _| div().max_w(px(480.)).child(tip.clone()))
                                        .build(window, cx)
                                }),
                        )
                        .when(gate == Gate::Retry && !self.prefs.update_before_play, |d| {
                            d.child(
                                link("update-failed-dismiss", tr("Dismiss"), p)
                                    .flex_shrink_0()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.updates.dismiss_failure();
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(gate == Gate::Retry && self.prefs.update_before_play, |d| {
                            d.child(
                                link("play-anyway", "Play without updating", p)
                                    .flex_shrink_0()
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.play_anyway(window, cx)),
                                    ),
                            )
                        })
                        .when(gate == Gate::Play && u.held.is_some(), |d| {
                            d.child(
                                link("update-addon-again", "Try again", p)
                                    .flex_shrink_0()
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.retry_addon(window, cx)),
                                    ),
                            )
                        }),
                )
            }
        }
    }

    pub(crate) fn update_button(&self, gate: Gate, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let u = &self.updates;
        let summary = updater::summary(&u.plan().versions());
        let (progress, detail) = match &u.progress {
            Some((done, text)) => (Some(*done), text.clone()),
            None => (None, summary.clone()),
        };
        let (icon, label, sub, bg, fg, active) = match gate {
            Gate::Installing => (
                IconName::LoaderCircle,
                match progress {
                    Some(done) => trf!("Updating {percent}", percent = crate::ui::format::percent(done)),
                    None => tr("Updating…").into(),
                },
                detail,
                p.elevated,
                p.text,
                false,
            ),
            Gate::Restarting => (
                IconName::LoaderCircle,
                "Restarting…".into(),
                updater::summary(&u.restarting),
                p.elevated,
                p.text,
                false,
            ),
            Gate::Retry => (
                IconName::RotateCw,
                "Retry update".into(),
                summary,
                p.accent_fill,
                p.on_accent,
                true,
            ),
            Gate::Update | Gate::Play => (
                IconName::CircleArrowUp,
                "Update".into(),
                summary,
                p.accent_fill,
                p.on_accent,
                true,
            ),
        };
        div()
            .id("play")
            .relative()
            .overflow_hidden()
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(BUTTON_WIDTH))
            .flex_shrink_0()
            .rounded(px(8.))
            .bg(bg)
            .text_color(fg)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .when(!active, |d| d.border_1().border_color(p.border))
            .when(active, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(p.accent_fill_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.start_updates(window, cx)))
            })
            .map(|d| match icon {
                IconName::LoaderCircle => d.child(Spinner::new().icon(icon).with_size(px(18.))),
                _ => d.child(Icon::new(icon).size(px(18.))),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(font_px(11.))
                            .truncate()
                            .text_color(if active { p.on_accent } else { p.text_muted })
                            .when(active, |d| d.opacity(0.85))
                            .child(sub),
                    ),
            )
            .when_some(progress.filter(|_| gate == Gate::Installing), |d, done| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .h(px(4.))
                        .w(relative(done.clamp(0., 1.)))
                        .bg(p.accent),
                )
            })
            .into_any_element()
    }

    /// Update beside Play, just its icon without `word`, with what it installs, or why it failed last time, in the
    /// tooltip.
    pub(crate) fn update_beside_button(
        &self,
        gate: Gate,
        word: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tip = match &self.updates.phase {
            Phase::Failed(error) => error.clone(),
            _ => trf!(
                "Update available: {versions}",
                versions = updater::describe(&self.updates.plan().versions())
            ),
        };
        let tip = SharedString::from(tip);
        let (icon, colour) = match gate {
            Gate::Retry => (IconName::RotateCw, p.error),
            _ => (IconName::CircleArrowUp, p.accent_hi),
        };
        h_flex()
            .id("update-beside-play")
            .h(px(crate::shell::topbar::ACTION_HEIGHT))
            .w(px(if word { BESIDE_WIDTH } else { BESIDE_ICON_WIDTH }))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(if word { p.elevated } else { colour.opacity(0.2) })
            .text_color(p.text)
            .cursor_pointer()
            .hover(move |s| s.bg(p.selected))
            .child(Icon::new(icon).size(px(18.)).text_color(colour))
            .when(word, |d| {
                d.child(
                    div()
                        .text_size(font_px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("Update")),
                )
            })
            .tooltip(move |window, cx| {
                let tip = tip.clone();
                Tooltip::element(move |_, _| div().max_w(px(480.)).child(tip.clone())).build(window, cx)
            })
            .on_click(cx.listener(|this, _, window, cx| this.start_updates(window, cx)))
            .into_any_element()
    }

    pub(crate) fn launcher_notices(&self) -> Vec<String> {
        if !self.prefs.update_check || !self.updates.runs_from_release() {
            return Vec::new();
        }
        match self.updates.blocked_notice() {
            Some((version, _, reason)) => vec![blocked_text(&version, reason)],
            None => self.updates.waiting_notice().into_iter().collect(),
        }
    }

    pub(crate) fn update_bar(&self, p: Palette) -> Option<impl IntoElement> {
        if !self.prefs.update_check || !self.updates.runs_from_release() {
            return None;
        }
        let bar = h_flex()
            .id("update-bar")
            .flex_shrink_0()
            .px(px(16.))
            .py(px(8.))
            .gap(px(12.))
            .bg(p.surface)
            .text_size(font_px(13.));
        let Some((version, tag, reason)) = self.updates.blocked_notice() else {
            let notice = self.updates.waiting_notice()?;
            return Some(
                bar.text_color(p.text_muted)
                    .child(Icon::new(IconName::Info).size(px(16.)))
                    .child(div().flex_1().min_w_0().truncate().child(notice)),
            );
        };
        let notes = update::notes_url(&tag);
        let fix = reason == update::DATA_IN_INSTALL;
        Some(
            bar.child(
                Icon::new(IconName::CircleArrowUp)
                    .size(px(16.))
                    .text_color(p.accent),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(blocked_text(&version, reason)),
            )
            .when(fix, |d| {
                d.child(
                    link("update-move-data", "Moving your addons and saves", p)
                        .flex_shrink_0()
                        .on_click(|_, _, cx| cx.open_url(MOVE_DOCS)),
                )
            })
            .child(
                link("update-release", "Release page", p)
                    .flex_shrink_0()
                    .on_click(move |_, _, cx| cx.open_url(&notes)),
            ),
        )
    }
}

/// The play states an update waits for.
fn holds_updates(state: &PlayState) -> bool {
    matches!(
        state,
        PlayState::Running
            | PlayState::Elsewhere(_)
            | PlayState::Launching
            | PlayState::Preparing
            | PlayState::Restoring
            | PlayState::Detecting
            | PlayState::Checking
            | PlayState::Building
    )
}

/// The states of another game an update waits for.
fn side_holds_updates(state: SideState) -> bool {
    matches!(
        state,
        SideState::Starting | SideState::Running | SideState::Stopping
    )
}

/// Play without updating starts the game the player is on: a side game plays through its own button, not F1 25's.
fn plays_side(side_active: bool) -> bool {
    side_active
}

/// The play states and the addon queue an update waits for.
fn told_gate(install: Gate, before_play: bool, quiet: bool) -> Gate {
    match install {
        Gate::Retry if quiet => install,
        install => updater::play_gate(install, before_play),
    }
}

fn update_held(state: &PlayState, addons_updating: bool) -> bool {
    addons_updating || holds_updates(state)
}

pub(crate) struct UpdatesNeeds<'a> {
    pub(crate) store: &'a Store,
    /// The data folder is moving; nothing checks until it is done.
    pub(crate) locked: bool,
    /// The game or a launch holds updates back.
    pub(crate) busy: bool,
    /// The signed-in session's token, for the redesign trial's question.
    pub(crate) token: Option<String>,
    /// What a launcher that starts again opens to bring the player back into their room.
    pub(crate) room: Option<String>,
}

pub(crate) enum UpdatesChange {
    /// The managed addon was installed or updated, so the installed addons changed on disk.
    Installed,
}

impl Hosted for Updates {
    type Needs<'a> = UpdatesNeeds<'a>;
    type Change = UpdatesChange;
}

impl Host<Updates> for Shell {
    fn split(&mut self) -> (&mut Updates, UpdatesNeeds<'_>) {
        let locked = self.data_move_locked();
        let busy = self.updates_held(&self.play_state());
        (
            &mut self.updates,
            UpdatesNeeds {
                store: &self.store,
                locked,
                busy,
                token: self.account.session.as_ref().map(|s| s.token.clone()),
                room: self.rooms.kept_across_restart(),
            },
        )
    }

    fn changed(&mut self, change: UpdatesChange, cx: &mut Context<Self>) {
        match change {
            UpdatesChange::Installed => self.reload(cx),
        }
    }
}

impl Updates {
    pub(crate) fn watch<H: Host<Self>>(cx: &mut Context<H>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |host, cx| Self::tick(host, false, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(TICK).await;
            }
        })
    }

    pub(crate) fn tick<H: Host<Self>>(host: &mut H, manual: bool, cx: &mut Context<H>) {
        Self::ask_trial(host, cx);
        let (u, needs) = host.split();
        let now = update::now_secs();
        let check_launcher = needs.store.config().updates.check;
        let addon_due = !manual && u.addon.probe_due(now);
        let launcher_due = manual || ((check_launcher || u.switch_now) && u.launcher.probe_due(now));
        if u.checking
            || matches!(u.phase, Phase::Installing | Phase::Restarting)
            || !(addon_due || launcher_due)
            || needs.locked
        {
            return;
        }
        u.checking = true;
        cx.notify();
        let (mut addon, mut launcher) = (u.addon.clone(), u.launcher.clone());
        let store = needs.store.clone();
        cx.spawn(async move |this, cx| {
            let (addon, launcher, installed) = cx
                .background_executor()
                .spawn(async move {
                    let installed = managed::installed(&store);
                    let current = update::current_version();
                    if launcher_due {
                        launcher.check(Part::Launcher, Some(&update::current_build()), true, now);
                    }
                    if addon_due {
                        addon.check(&store, installed.as_ref(), &current, now);
                    }
                    (addon, launcher, installed)
                })
                .await;
            this.update(cx, |host, cx| Self::checked(host, addon, launcher, installed, cx))
                .ok();
        })
        .detach();
    }

    /// Asks the server who tries the redesign, every [`TRIAL_EVERY`] and whenever the player signs in or out, and
    /// follows the line its answer gives.
    fn ask_trial<H: Host<Self>>(host: &mut H, cx: &mut Context<H>) {
        let (u, needs) = host.split();
        let now = update::now_secs();
        if u.trial.asking || needs.locked || (now < u.trial.ask_at && u.trial.token == needs.token) {
            return;
        }
        u.trial.asking = true;
        let token = needs.token.clone();
        let root = needs.store.root.clone();
        cx.spawn(async move |this, cx| {
            let asked = token.clone();
            let (answer, install) = cx
                .background_executor()
                .spawn(async move {
                    let answer = design::invite(token.as_deref());
                    let install = swofty_core::online::server::usage::install_id(&root);
                    (answer, install)
                })
                .await;
            this.update(cx, |host, cx| {
                let (u, needs) = host.split();
                let old_design = needs.store.config().updates.old_design;
                u.trial.asking = false;
                u.trial.token = asked;
                let now = update::now_secs();
                let error = answer.as_ref().err().cloned();
                log_change(Part::Launcher, &u.trial.error, &error);
                u.trial.error = error;
                match answer {
                    Ok(invite) => {
                        u.trial.invite = Some(invite);
                        u.trial.ask_at = now + TRIAL_EVERY;
                    }
                    Err(_) => u.trial.ask_at = now + TRIAL_RETRY,
                }
                let line = u.wanted_line(old_design, install.as_deref());
                u.follow_line(line);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn checked<H: Host<Self>>(
        host: &mut H,
        addon: Catalog,
        launcher: Track,
        installed: Option<Version>,
        cx: &mut Context<H>,
    ) {
        if let Some(release) = host.split().0.took_check(addon, launcher, installed) {
            Self::add_missing(host, release, cx);
        }
        let (u, needs) = host.split();
        let plan = match u.switch_now && !u.plan().is_empty() && u.gate(needs.busy) == Gate::Update {
            true => {
                u.switch_now = false;
                Some(u.plan())
            }
            false => u.follow_up(needs.busy),
        };
        if let Some(plan) = plan {
            let task = Self::run_plan(host, plan, false, cx);
            cx.spawn(async move |this, cx| {
                let ran = task.await;
                this.update(cx, |host, cx| Self::finish(host, ran, cx)).ok();
            })
            .detach();
        }
        cx.notify();
    }

    fn add_missing<H: Host<Self>>(host: &mut H, release: Release, cx: &mut Context<H>) {
        let (u, needs) = host.split();
        u.adding = true;
        let store = needs.store.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let launcher = update::current_version();
                    managed::install_release(&store, &release, &launcher, &Reporter(Shared::default()))
                })
                .await;
            this.update(cx, |host, cx| {
                let u = host.split().0;
                u.adding = false;
                match result {
                    Ok(version) => {
                        eprintln!("swofty-launcher: installed {} {version}", managed::ID);
                        crate::app::app_log::note(&format!("update: installed {} {version}", managed::ID));
                        u.addon_installed = Some(version);
                        host.changed(UpdatesChange::Installed, cx);
                    }
                    Err(e) => {
                        eprintln!("swofty-launcher: could not install {}: {e}", managed::ID);
                        crate::app::app_log::action("update")
                            .addon(managed::ID)
                            .failed(&e);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn run_plan<H: Host<Self>>(
        host: &mut H,
        plan: Plan,
        restarts: bool,
        cx: &mut Context<H>,
    ) -> Task<Ran> {
        let u = host.split().0;
        u.phase = Phase::Installing;
        u.restarts = restarts || plan.launcher.is_some();
        let shared: Shared = Arc::new(Mutex::new(Some((0., "Starting the update".into()))));
        let reporter = Reporter(shared.clone());
        Self::follow_progress(host, shared, cx);
        let (u, needs) = host.split();
        let store = needs.store.clone();
        let copy = u.copy.clone().ok();
        cx.background_executor().spawn(async move {
            let current = update::current_version();
            let ran = updater::run(&plan, &current, &reporter, |part, release, launcher, progress| {
                updater::install(&store, copy.as_ref(), part, release, launcher, progress)
            });
            if let Ok(mut p) = reporter.0.lock() {
                *p = None;
            }
            ran
        })
    }

    pub(crate) fn finish<H: Host<Self>>(host: &mut H, ran: Ran, cx: &mut Context<H>) -> Option<String> {
        let u = host.split().0;
        u.progress = None;
        if let Some(version) = ran.addon() {
            u.addon_installed = Some(version.clone());
        }
        if let Some(tag) = ran.failed_tag(Part::Addon) {
            u.held = Some(tag.to_owned());
        }
        let error = ran.error();
        if let Some(e) = &error {
            crate::app::app_log::action("update").failed(e);
        }
        if ran.launcher().is_some() || (u.restarts && ran.restart()) {
            crate::app::app_log::note(&updater::installed_line(&ran.done));
            u.phase = Phase::Restarting;
            u.restarting = ran.done.clone();
            let launcher = ran.launcher().map(|v| format!("v{v}"));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(RESTART_DELAY).await;
                this.update(cx, |host, cx| Self::restart(host, launcher, cx)).ok();
            })
            .detach();
            cx.notify();
            return None;
        }
        u.phase = match &error {
            Some(e) => Phase::Failed(trf!("Update failed: {e}", e = e)),
            None => Phase::Idle,
        };
        if ran.addon().is_some() {
            host.changed(UpdatesChange::Installed, cx);
        }
        cx.notify();
        error
    }

    fn follow_progress<H: Host<Self>>(host: &mut H, shared: Shared, cx: &mut Context<H>) {
        host.split().0.progress = shared.lock().ok().and_then(|p| p.clone());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let now = shared.lock().ok().and_then(|p| p.clone());
                let done = now.is_none();
                if this
                    .update(cx, |host, cx| {
                        if now.is_some() {
                            host.split().0.progress = now;
                        }
                        cx.notify();
                    })
                    .is_err()
                    || done
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn restart<H: Host<Self>>(host: &mut H, launcher: Option<String>, cx: &mut Context<H>) {
        let (u, needs) = host.split();
        let room = needs.room;
        let exe = match &u.copy {
            Ok(install) => Ok(install.launcher()),
            Err(_) => std::env::current_exe(),
        };
        let mut command = match exe {
            Ok(exe) => std::process::Command::new(exe),
            Err(e) => {
                crate::app::app_log::note(&format!("update: could not find the launcher to restart: {e}"));
                u.phase = Phase::Failed(trf!(
                    "Updated, but could not restart: {e}. Close and reopen the launcher.",
                    e = e
                ));
                cx.notify();
                return;
            }
        };
        command.env_remove(update::PRETEND_ENV);
        command.args(run_as_admin::args_opening([], room.as_deref()));
        match &launcher {
            Some(tag) => command.env(updater::UPDATED_ENV, tag),
            None => command.env_remove(updater::UPDATED_ENV),
        };
        let program = Path::new(command.get_program()).to_path_buf();
        crate::app::one_launcher::release();
        let spawned = command.spawn();
        crate::app::app_log::scrubbed(&updater::restart_line(
            &program,
            spawned.as_ref().map(std::process::Child::id),
        ));
        match spawned {
            Ok(_) => {
                crate::features::multiplayer::closing::stay();
                cx.quit()
            }
            Err(e) => {
                crate::app::one_launcher::take_back(cx);
                u.phase = Phase::Failed(match Block::of(&program, &e) {
                    Some(b) => trf!("Updated, but could not restart: {e}", e = b.text()),
                    None => trf!(
                        "Updated, but could not restart: {e}. Close and reopen the launcher.",
                        e = e
                    ),
                });
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn blocked() -> Updates {
        let mut u = Updates::new().following(Channel::Stable);
        u.line = Channel::Stable;
        u.copy = Err(update::DATA_IN_INSTALL.into());
        u.launcher.on_manifest(
            Part::Launcher,
            Release {
                tag_name: "v999.0.0".into(),
                assets: [
                    update::asset_name("v999.0.0", std::env::consts::OS, std::env::consts::ARCH).unwrap(),
                    update::SUMS_FILE.into(),
                ]
                .into_iter()
                .map(|name| update::Asset {
                    browser_download_url: format!("https://example.invalid/{name}"),
                    name,
                    size: 10,
                    digest: None,
                })
                .collect(),
                ..Default::default()
            },
            0,
        );
        u
    }

    #[test]
    fn a_failed_update_beside_play_is_told_where_nothing_else_is() {
        for quiet in [true, false] {
            assert_eq!(told_gate(Gate::Retry, true, quiet), Gate::Retry);
            assert_eq!(told_gate(Gate::Update, true, quiet), Gate::Update);
            assert_eq!(told_gate(Gate::Update, false, quiet), Gate::Play);
            assert_eq!(told_gate(Gate::Installing, false, quiet), Gate::Installing);
            assert_eq!(told_gate(Gate::Play, false, quiet), Gate::Play);
        }
        assert_eq!(told_gate(Gate::Retry, false, true), Gate::Retry);
        assert_eq!(told_gate(Gate::Retry, false, false), Gate::Play);
    }

    #[test]
    fn a_dismissed_failure_leaves_the_update_waiting_and_a_running_one_alone() {
        let mut u = Updates::new();
        u.phase = Phase::Failed("no".into());
        u.expected = Some("v999.0.0".into());
        u.dismiss_failure();
        assert_eq!((&u.phase, &u.expected), (&Phase::Idle, &None));
        u.phase = Phase::Installing;
        u.dismiss_failure();
        assert_eq!(u.phase, Phase::Installing);
    }

    #[test]
    fn the_trial_moves_an_install_only_on_an_answer_and_never_after_going_back() {
        let mut u = Updates::new();
        let out = Some("ffffffffaaaaaaaaaaaaaaaaaaaaaaaa");
        let drawn = Some("00000000aaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(u.wanted_line(false, drawn), u.line);
        let invite = |percent, invited, known| Invite {
            percent,
            invited,
            known,
        };
        u.trial.invite = Some(invite(1., false, true));
        assert_eq!(u.wanted_line(false, drawn), Channel::Design);
        assert_eq!(u.wanted_line(false, out), Channel::Stable);
        assert_eq!(u.wanted_line(true, drawn), Channel::Stable);
        u.trial.invite = Some(invite(0., true, true));
        assert_eq!(u.wanted_line(false, out), Channel::Design);
        assert_eq!(u.wanted_line(true, out), Channel::Stable);
        u.trial.invite = Some(invite(0., false, false));
        u.line = Channel::Design;
        assert_eq!(u.wanted_line(false, out), Channel::Design);
    }

    #[test]
    fn following_another_line_starts_a_fresh_check_on_it_but_not_mid_install() {
        let mut u = Updates::new();
        assert_eq!(u.launcher.channel, Some(u.line));
        u.launcher.tag = Some("v1.0.0".into());
        u.launcher.probe_at = 999;
        let other = match u.line {
            Channel::Stable => Channel::Design,
            Channel::Design => Channel::Stable,
        };
        u.follow_line(other);
        assert_eq!((u.line, u.launcher.channel), (other, Some(other)));
        assert!(u.launcher.tag.is_none() && u.launcher.probe_at == 0);
        let back = match other {
            Channel::Stable => Channel::Design,
            Channel::Design => Channel::Stable,
        };
        u.phase = Phase::Installing;
        u.follow_line(back);
        assert_eq!(u.line, other);
    }

    #[test]
    fn a_check_of_the_line_left_behind_does_not_replace_the_new_lines_track() {
        let mut u = Updates::new();
        let stale = u.launcher.clone();
        let other = match u.line {
            Channel::Stable => Channel::Design,
            Channel::Design => Channel::Stable,
        };
        u.follow_line(other);
        let mut checked = stale;
        checked.tag = Some("v999.0.0".into());
        u.took_check(u.addon.clone(), checked, None);
        assert_eq!(u.launcher.channel, Some(other));
        assert!(u.launcher.tag.is_none());
    }

    #[test]
    fn a_data_folder_inside_the_install_shows_one_notice_and_no_update() {
        let u = blocked();
        let (version, tag, reason) = u.blocked_notice().unwrap();
        assert_eq!(version, Version::new(999, 0, 0));
        assert_eq!(tag, "v999.0.0");
        assert_eq!(reason, update::DATA_IN_INSTALL);
        assert!(u.plan().is_empty());
        assert_eq!(updater::gate(&u.phase, !u.plan().is_empty(), false), Gate::Play);
    }

    #[test]
    fn play_without_updating_follows_the_game_the_player_is_on() {
        assert!(plays_side(true));
        assert!(!plays_side(false));
    }

    #[test]
    fn a_source_build_is_not_a_release_copy_but_a_data_conflict_is() {
        let mut u = blocked();
        assert!(u.runs_from_release());
        u.copy = Err("this copy does not run from a release folder".into());
        assert!(!u.runs_from_release());
    }

    #[test]
    fn a_tag_without_a_verified_download_is_not_an_update() {
        let mut u = blocked();
        u.launcher.release = None;
        assert!(u.available_launcher(&Version::new(1, 12, 0)).is_none());
        assert!(u.blocked_notice().is_none());
    }

    #[test]
    fn about_detects_a_release_even_without_an_install_plan() {
        let u = blocked();
        assert!(u.plan().is_empty());
        assert_eq!(
            u.available_launcher(&Version::new(1, 12, 0)),
            Some(Version::new(999, 0, 0))
        );
        assert!(u.available_launcher(&Version::new(999, 0, 0)).is_none());
    }

    #[test]
    fn no_notice_when_the_launcher_is_current() {
        let mut u = blocked();
        u.launcher.tag = Some(format!("v{}", update::current_build()));
        assert!(u.blocked_notice().is_none());
    }

    #[test]
    fn an_update_waits_while_another_game_starts_runs_or_stops() {
        for busy in [SideState::Starting, SideState::Running, SideState::Stopping] {
            assert!(side_holds_updates(busy));
        }
        for idle in [
            SideState::Ready,
            SideState::Detecting,
            SideState::NotFound,
            SideState::NoCore,
        ] {
            assert!(!side_holds_updates(idle));
        }
    }

    #[test]
    fn an_update_waits_while_the_game_runs_or_gets_ready() {
        for busy in [
            PlayState::Running,
            PlayState::Launching,
            PlayState::Checking,
            PlayState::Building,
        ] {
            assert!(holds_updates(&busy));
        }
        for free in [PlayState::Ready, PlayState::NotInstalled] {
            assert!(!holds_updates(&free));
        }
    }

    #[test]
    fn a_launcher_update_waits_for_the_addon_queue_and_installs_once_it_is_empty() {
        let mut u = Updates::new();
        u.launcher.tag = Some("v999.0.0".into());
        u.launcher.release = Some(Release::default());
        let held = update_held(&PlayState::Ready, true);
        assert!(held);
        assert_eq!(updater::gate(&u.phase, true, held), Gate::Play);
        assert!(u.follow_up(held).is_none());
        let held = update_held(&PlayState::Ready, false);
        assert!(!held);
        assert_eq!(updater::gate(&u.phase, true, held), Gate::Update);
    }

    #[test]
    fn a_check_with_nothing_new_ends_the_check_and_installs_nothing() {
        let mut u = Updates::new();
        u.checking = true;
        assert!(
            u.took_check(Catalog::default(), Track::default(), Some(Version::new(1, 0, 0)))
                .is_none()
        );
        assert!(!u.checking);
        assert_eq!(u.addon_installed, Some(Version::new(1, 0, 0)));
        assert!(u.follow_up(false).is_none());
    }
}
