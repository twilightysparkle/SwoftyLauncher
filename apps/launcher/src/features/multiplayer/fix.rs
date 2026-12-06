use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swofty_core::catalog;
use swofty_core::online::multiplayer::client::Local;
use swofty_core::online::multiplayer::matching::{self, Blocker, Own, Progress, ROOM_PROFILE, Unlisted};
use swofty_core::online::multiplayer::types::{
    FixStep, HostPrint, Phase, SessionState, StepProblem, StepState,
};
use swofty_core::store::Store;
use swofty_i18n::{tr, trf, trn};

use super::model::{blocker_line, repeats, replace_lines};
use super::state::read_local;

/// Matching the host's addons for a room launch: the Addon Browser installs, then the room profile, for the
/// host's fingerprint `for_digest`. The room launch waits until it is done.
#[derive(Default)]
pub(crate) struct RoomFix {
    pub(super) for_digest: Option<String>,
    pub(super) running: Option<Arc<Mutex<Progress>>>,
    pub(super) failed: Option<FixFailure>,
    pub(super) done: bool,
    pub(super) finished_at: Option<Instant>,
}

/// How long the room launch waits after the match for the session to take the room profile's fingerprint, so
/// its launch ask lends the host's ids for the addons just installed.
pub(crate) const SETTLE: Duration = Duration::from_secs(1);

/// The problem code of an addons step that waits for addons the player has to add to the Library.
pub(crate) const ADDONS_MISSING: &str = "addons_missing";

/// Why matching the host's addons stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixFailure {
    /// The host's addons the Addon Browser doesn't have and this player's Library lacks, as "name version":
    /// a private room's own addons, which the player gets from the host.
    Missing(Vec<String>),
    Other(String),
}

impl From<String> for FixFailure {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

impl std::fmt::Display for FixFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(names) => write!(f, "not in the Library: {}", names.join(", ")),
            Self::Other(why) => f.write_str(why),
        }
    }
}

/// The host's addons this player has to add to the Library, from the blockers of a match: the ones the Addon
/// Browser doesn't have, or has only as another copy. Anything else that blocks the match is the error, as one
/// sentence.
pub(crate) fn missing_addons(blockers: &[Blocker]) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for b in blockers {
        match b {
            Blocker::Addon {
                name,
                version,
                why: Unlisted::NotListed | Unlisted::OtherCopy,
            } => names.push(format!("{name} {version}")),
            other => return Err(blocker_line(other)),
        }
    }
    Ok(names)
}

/// What the addons step shows while the launcher matches the host's addons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixView {
    Running(Progress),
    Failed(FixFailure),
}

impl RoomFix {
    /// Whether the room launch waits at `now`: the host's addons are in and the room profile isn't built for
    /// them, or was built less than [`SETTLE`] ago.
    pub(crate) fn holds(&self, host: Option<&HostPrint>, now: Instant) -> bool {
        let settled = self
            .finished_at
            .is_some_and(|at| now.saturating_duration_since(at) >= SETTLE);
        host.is_some_and(|h| !(self.done && settled && self.for_digest.as_deref() == Some(h.digest.as_str())))
    }

    /// Whether a match should start for `host`: one isn't running or failed, it isn't for these addons
    /// already, and the room's game isn't starting or running (`launched`).
    pub(crate) fn due(&self, host: Option<&HostPrint>, launched: bool) -> bool {
        host.is_some_and(|h| {
            self.running.is_none()
                && self.failed.is_none()
                && !launched
                && self.for_digest.as_deref() != Some(h.digest.as_str())
        })
    }

    pub(crate) fn begin(&mut self, digest: &str) -> Arc<Mutex<Progress>> {
        let progress = Arc::new(Mutex::new(Progress::default()));
        self.for_digest = Some(digest.to_owned());
        self.running = Some(progress.clone());
        self.failed = None;
        self.done = false;
        self.finished_at = None;
        progress
    }

    pub(crate) fn finish(&mut self, result: Result<(), FixFailure>, now: Instant) {
        self.running = None;
        self.finished_at = Some(now);
        match result {
            Ok(()) => self.done = true,
            Err(why) => self.failed = Some(why),
        }
    }

    /// Clears a failure so the match runs again. True when there was one.
    pub(crate) fn retry(&mut self) -> bool {
        if self.failed.take().is_none() {
            return false;
        }
        self.for_digest = None;
        true
    }

    pub(crate) fn view(&self) -> Option<FixView> {
        if let Some(progress) = &self.running {
            let now = progress.lock().map(|p| p.clone()).unwrap_or_default();
            return Some(FixView::Running(now));
        }
        self.failed.clone().map(FixView::Failed)
    }
}

const MB: f64 = 1024.0 * 1024.0;

pub(crate) fn progress_line(p: &Progress) -> String {
    if p.total == 0 {
        return tr("Turning on the host's addons").to_owned();
    }
    let at = match &p.replacing {
        Some(mine) => trf!(
            "Installs {name} {version}, replacing your {mine}",
            name = p.name,
            version = p.version,
            mine = mine
        ),
        None => trf!("Installing {name} {version}", name = p.name, version = p.version),
    };
    trf!(
        "{at}: {done} of {total} addons, {mb} of {total_mb} MB",
        at = at,
        done = p.done.min(p.total),
        total = p.total,
        mb = format!("{:.0}", p.bytes as f64 / MB),
        total_mb = format!("{:.0}", p.total_bytes as f64 / MB)
    )
}

/// The session's addons step as the launcher's match makes it: active with its progress, failed with the addons
/// to add to the Library, or failed with Retry.
pub(crate) fn patch(state: &mut SessionState, fix: &FixView) {
    let Some(step) = state.steps.iter_mut().find(|s| s.id == "addons") else {
        return;
    };
    step.warning = false;
    match fix {
        FixView::Running(p) => {
            step.state = StepState::Active;
            step.problem = None;
            step.detail = Some(progress_line(p));
        }
        FixView::Failed(FixFailure::Missing(names)) => {
            step.state = StepState::Failed;
            step.detail = None;
            step.problem = Some(StepProblem {
                code: ADDONS_MISSING.into(),
                text: trn(
                    names.len(),
                    "Add this addon to your Library to join",
                    "Add these {count} addons to your Library to join",
                ),
                detail: Some(
                    tr("They aren't on the Addon Browser, so get them from the host. The rest of the host's addons are already on in this room's profile.")
                        .to_owned(),
                ),
                retry: Some(true),
                fix_plan: names
                    .iter()
                    .map(|line| FixStep::Manual { line: line.clone() })
                    .collect(),
                warning: false,
            });
        }
        FixView::Failed(FixFailure::Other(why)) => {
            step.state = StepState::Failed;
            step.detail = None;
            step.problem = Some(StepProblem {
                code: "addons_install_failed".into(),
                text: trf!("Couldn't match the host's addons: {why}", why = why),
                detail: None,
                retry: Some(true),
                fix_plan: Vec::new(),
                warning: false,
            });
        }
    }
}

/// Before a joiner's game is built for the room, its built-in and build-hook addons print from their data
/// files and profile state, not from a build, so they can't equal the host's built prints and the module
/// reports an addons mismatch. Until a build has happened that is expected, not a difference to act on: the
/// build and restart steps already say what to do, so surfacing it as a "doesn't match the host's" alert only
/// alarms the player. This clears that mismatch from the addons step and the session problem while no build
/// has happened and the mismatch has no addon-level fix. A mismatch with a fix (a version, an addon to turn
/// off, an option or the load order), or one still reported once the game is built, is a real difference and
/// is left alone.
pub(crate) fn hide_unbuilt_mismatch(state: &mut SessionState) {
    if built_for_room(state) {
        return;
    }
    let Some(step) = state.steps.iter_mut().find(|s| s.id == "addons") else {
        return;
    };
    let unbuilt = step.warns()
        && step
            .problem
            .as_ref()
            .is_some_and(|p| p.code == "addons_differ" && !actionable(&p.fix_plan));
    if !unbuilt {
        return;
    }
    let text = step.problem.take().map(|p| p.text);
    step.warning = false;
    if let Some(text) = text
        && state.problem.as_ref().is_some_and(|p| repeats(&p.text, &text))
    {
        state.problem = None;
    }
}

/// Whether the room's game has been built and started, so its profile now prints from that build: the session
/// has reached the lobby or the race, or the step that starts F1 25 has finished. The build step finishes when
/// F1 25 is asked to start, before the game is built, so it doesn't count. A module without a game step counts
/// any finished step after the addons step.
fn built_for_room(state: &SessionState) -> bool {
    if matches!(state.phase, Phase::InLobby | Phase::Racing) {
        return true;
    }
    if let Some(game) = state.steps.iter().find(|s| s.id == "game") {
        return game.state == StepState::Done;
    }
    match state.steps.iter().position(|s| s.id == "addons") {
        Some(i) => state.steps[i + 1..].iter().any(|s| s.state == StepState::Done),
        None => false,
    }
}

/// Whether a fix plan has a step the launcher or player can act on, rather than only notes: a mismatch with one
/// is a real difference to fix, not the game merely not being built yet.
fn actionable(plan: &[FixStep]) -> bool {
    plan.iter().any(|s| !matches!(s, FixStep::Manual { .. }))
}

/// Installs what the host's addons need from the Addon Browser, builds the room profile and reads its
/// fingerprint, off the UI thread. `own_profile` gives only the player's cosmetic addons.
pub(crate) fn run(
    store: &Store,
    own_profile: &str,
    dir: &Path,
    host: &HostPrint,
    progress: &Mutex<Progress>,
) -> Result<(Local, Vec<String>), FixFailure> {
    let latest = catalog::fetch(&store.root)
        .ok()
        .or_else(|| catalog::cached(&store.root))
        .ok_or_else(|| tr("the Addon Browser can't be reached").to_owned())?;
    let game =
        swofty_core::install::Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let mut own = Own::read(store, Some(&game)).map_err(|e| e.to_string())?;
    own.catalog = latest.clone();
    let plan = matching::plan_for(host, &own);
    let missing = missing_addons(&plan.blockers)?;
    if !missing.is_empty() {
        return Err(FixFailure::Missing(missing));
    }
    let launcher = swofty_core::updates::release::current_version();
    matching::install_all(
        &plan,
        &latest,
        &launcher,
        &|addon, v, bytes| matching::install_listed(store, &latest, addon, v, bytes),
        &|p| {
            if let Ok(mut now) = progress.lock() {
                *now = p.clone();
            }
        },
    )?;
    matching::write_room_profile(store, &host.addons, &host.options, own_profile)
        .map_err(|e| e.to_string())?;
    let local = read_local(store, ROOM_PROFILE, dir)?;
    Ok((local, replace_lines(&plan)))
}
