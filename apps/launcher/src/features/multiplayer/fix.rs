use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use swofty_core::catalog;
use swofty_core::game_folder::reading::{ReadWatch, Reading};
use swofty_core::online::multiplayer::client::{self as diag, Local};
use swofty_core::online::multiplayer::matching::{
    self, Blocker, CAREER_PROFILE, LeftOff, Own, Plan, Progress, ROOM_PROFILE, Unlisted,
};
use swofty_core::online::multiplayer::types::{
    CareerKind, CareerProfile, CareerTerms, FixStep, HostAddon, HostPrint, LaunchAsk, Phase, SessionState,
    StepProblem, StepState,
};
use swofty_core::profile::CareerCalendar;
use swofty_core::store::Store;
use swofty_i18n::{tr, trf, trn};

use super::model::{barred_lines, blocker_line, left_off_title, repeats, replace_lines};
use super::state::read_local;
use crate::ui::format::size;

/// Matching the host's addons for a room launch, or a career's set: the Addon Browser installs, then the room
/// or career profile, for the target `for_digest` ([`Target::key`]). The room launch waits until it is done.
#[derive(Default)]
pub(crate) struct RoomFix {
    pub(super) for_digest: Option<String>,
    pub(super) running: Option<Arc<Mutex<Progress>>>,
    pub(super) failed: Option<FixFailure>,
    pub(super) done: bool,
    pub(super) finished_at: Option<Instant>,
    /// What the match that finished gave the session.
    pub(super) handed: Option<Handed>,
    /// The player's cosmetic addons the match left off the room's profile.
    pub(super) left_off: Vec<LeftOff>,
    /// The addons the match couldn't compare with the host's, as "name version".
    pub(super) unsure: Vec<String>,
    /// The match's read of the addon files.
    pub(super) watch: ReadWatch,
}

/// Leaving drops the room's progress handle, even during a download. A second visit
/// to the same host gets a new handle.
#[derive(Clone)]
pub(crate) struct MatchJob(Weak<Mutex<Progress>>, Arc<Mutex<Kept>>);

/// The addons whose old copies were kept, by name, and where each copy is.
pub(super) type Kept = Vec<(String, PathBuf)>;

/// Says where the copies are that a room's versions or the player replaced, or that the player removed.
pub(crate) fn kept_line(kept: &[(String, PathBuf)]) -> Option<String> {
    let folder = kept.first()?.1.parent()?;
    let names: Vec<&str> = kept.iter().map(|(name, _)| name.as_str()).collect();
    Some(match names.as_slice() {
        [name] => trf!(
            "Your previous copy of {addon} is kept for 14 days in {folder}.",
            addon = name,
            folder = folder.display()
        ),
        _ => trf!(
            "Your previous copies of {addons} are kept for 14 days in {folder}.",
            addons = names.join(", "),
            folder = folder.display()
        ),
    })
}

impl MatchJob {
    pub(crate) fn new(progress: &Arc<Mutex<Progress>>) -> Self {
        Self(Arc::downgrade(progress), Arc::default())
    }

    pub(crate) fn current(&self) -> Result<(), String> {
        self.0
            .upgrade()
            .map(|_| ())
            .ok_or_else(|| "room match cancelled".to_owned())
    }

    pub(super) fn keep(&self, name: &str, at: PathBuf) {
        let mut kept = self.1.lock().unwrap_or_else(|e| e.into_inner());
        kept.push((name.to_owned(), at));
    }

    /// The copies kept since it was last asked.
    pub(super) fn take_kept(&self) -> Kept {
        std::mem::take(&mut *self.1.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn report(&self, p: &Progress) {
        if let Some(progress) = self.0.upgrade()
            && let Ok(mut now) = progress.lock()
        {
            *now = p.clone();
        }
    }

    /// Let an in-flight install finish before the next worker reads the shared library.
    /// Only background workers wait here.
    fn enter(&self) -> Result<std::sync::MutexGuard<'static, ()>, String> {
        static WRITER: Mutex<()> = Mutex::new(());
        let guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        self.current()?;
        Ok(guard)
    }
}

/// What a finished match gave the session: the digest of the fingerprint it made, and the seq of the launch ask
/// the session had out before it got that fingerprint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Handed {
    pub(crate) print: String,
    pub(crate) out: Option<u32>,
}

/// How long the room launch waits after the match for the session to take the room profile's fingerprint, so
/// its launch ask lends the host's ids for the addons just installed.
pub(crate) const SETTLE: Duration = Duration::from_secs(1);

/// How long after the match the room launch waits for the session to ask again when its ask doesn't say which
/// fingerprint it is from: such a module asks again only when what it lends changes, so past this the launch takes
/// the ask it has.
pub(crate) const ASK_WAIT: Duration = Duration::from_secs(6);

/// How long after the match the room launch waits for an ask from the fingerprint the match gave the session
/// while the session's ask names another one.
pub(crate) const NAMED_ASK_WAIT: Duration = Duration::from_secs(30);

/// The problem code of an addons step that waits for addons the player has to add to the Library.
pub(crate) const ADDONS_MISSING: &str = "addons_missing";

/// Why matching the host's addons stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixFailure {
    /// The host's addons the Addon Browser doesn't have and this player's Library lacks, as "name version":
    /// a private room's own addons, which the player gets from the host.
    Missing(Vec<String>),
    /// A career set's addons that neither the Addon Browser nor the career rooms' list has and this player's
    /// Library lacks, as "name version".
    Needs(Vec<String>),
    /// The addons this player's copy of holds other files than the host's, as "name version": a race room
    /// doesn't start with them. `listed` when the Addon Browser has every one as the host installed it.
    OtherCopies {
        names: Vec<String>,
        listed: bool,
    },
    Other(String),
}

/// What the room's game is built for: the host's addons for a joiner, or the career's set for every player of
/// a career that has one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Target {
    Host(HostPrint),
    Career {
        set: CareerProfile,
        /// The ids the career's set leaves out, which stay off whatever this launcher makes of them.
        left_out: Vec<String>,
        host: bool,
    },
}

impl Target {
    /// What a match is for: the host's fingerprint, or the set's revision.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Host(print) => print.digest.clone(),
            Self::Career { set, .. } => format!("career:{}", set.rev),
        }
    }
}

/// The session's wait on a career room's build step while it reads the career's terms.
const READING_TERMS: &str = "reading the career's addons";

/// Whether a career room's session hasn't read the career's terms yet, so whether the career has a set isn't
/// known: its build step hasn't started, or waits for the terms.
fn terms_unread(state: &SessionState) -> bool {
    state
        .steps
        .iter()
        .find(|s| s.id == "build")
        .is_some_and(|step| match step.state {
            StepState::Pending | StepState::Unknown => true,
            StepState::Active => step.detail.as_deref().is_some_and(|d| repeats(d, READING_TERMS)),
            _ => false,
        })
}

/// What the room's game is built for in `state`: the set of the launch ask, else the career's terms, else for
/// a joiner the host's addons. A career room never builds from the host's addons before its terms say the
/// career has no set: a career from before sets has none, and plays as a race room does.
pub(crate) fn target(state: Option<&SessionState>, host_print: Option<&HostPrint>) -> Option<Target> {
    let state = state?;
    let terms = state.career.as_ref();
    let set = state
        .launch
        .as_ref()
        .and_then(|l| l.profile.as_ref())
        .or_else(|| terms.and_then(|t| t.profile.as_ref()));
    if let Some(set) = set {
        let kind = CareerKind::of(terms.and_then(|t| t.kind.as_deref())).unwrap_or_default();
        let setup = terms.and_then(|t| t.setup.as_ref());
        return Some(Target::Career {
            set: matching::with_setup(set.clone(), kind, setup),
            left_out: terms.map(CareerTerms::left_out).unwrap_or_default(),
            host: state.host,
        });
    }
    if super::career::is_career(state) && terms_unread(state) {
        return None;
    }
    host_print.filter(|_| !state.host).cloned().map(Target::Host)
}

impl From<String> for FixFailure {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

impl std::fmt::Display for FixFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(names) | Self::Needs(names) => {
                write!(f, "not in the Library: {}", names.join(", "))
            }
            Self::OtherCopies { names, .. } => write!(f, "other files than the host's: {}", names.join(", ")),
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
    /// Whether the room launch waits at `now` for the target with `key` ([`Target::key`]) before it takes up
    /// `ask`: the profile isn't built for it, was built less than [`SETTLE`] ago, or `ask` is one the session made
    /// before the match gave it the room profile's fingerprint ([`RoomFix::ask_wait`]).
    pub(crate) fn holds(&self, key: Option<&str>, ask: Option<&LaunchAsk>, now: Instant) -> bool {
        let Some(key) = key else {
            return false;
        };
        let built = self.done && self.for_digest.as_deref() == Some(key);
        let Some(since) = self
            .finished_at
            .filter(|_| built)
            .map(|at| now.saturating_duration_since(at))
        else {
            return true;
        };
        since < SETTLE
            || ask
                .and_then(|a| self.ask_wait(a))
                .is_some_and(|wait| since < wait)
    }

    /// Whether the room launch waits at `now` before it takes up `ask`, with the session's `state` and the host's
    /// print as the session has them now ([`RoomFix::holds`] for their [`target`]).
    pub(crate) fn waits(
        &self,
        state: &SessionState,
        host_print: Option<&HostPrint>,
        ask: &LaunchAsk,
        now: Instant,
    ) -> bool {
        let key = target(Some(state), host_print).map(|t| t.key());
        self.holds(key.as_deref(), Some(ask), now)
    }

    /// How long after the match the room launch waits while `ask` comes from the fingerprint the session had
    /// before the match: it names another fingerprint than the match gave the session ([`NAMED_ASK_WAIT`]), or,
    /// from a module that names none, it is the ask that was out then ([`ASK_WAIT`]). `None` for an ask from the
    /// match's fingerprint.
    fn ask_wait(&self, ask: &LaunchAsk) -> Option<Duration> {
        let handed = self.handed.as_ref()?;
        match &ask.local {
            Some(local) => (*local != handed.print).then_some(NAMED_ASK_WAIT),
            None => (handed.out == Some(ask.seq)).then_some(ASK_WAIT),
        }
    }

    /// Whether a match should start for the target with `key`: one isn't running or failed, it isn't for this
    /// target already, and the room's game isn't starting or running (`launched`).
    pub(crate) fn due(&self, key: Option<&str>, launched: bool) -> bool {
        let stopped = self.running.is_some() || self.failed.is_some();
        match_due(key, self.for_digest.as_deref(), stopped || launched)
    }

    pub(crate) fn begin(&mut self, digest: &str) -> Arc<Mutex<Progress>> {
        let progress = Arc::new(Mutex::new(Progress::default()));
        self.for_digest = Some(digest.to_owned());
        self.running = Some(progress.clone());
        self.failed = None;
        self.done = false;
        self.finished_at = None;
        self.handed = None;
        self.left_off = Vec::new();
        self.unsure = Vec::new();
        self.watch.stop();
        self.watch = ReadWatch::default();
        progress
    }

    pub(crate) fn owns(&self, job: &MatchJob) -> bool {
        self.running
            .as_ref()
            .is_some_and(|active| job.0.ptr_eq(&Arc::downgrade(active)))
    }

    pub(crate) fn finish(&mut self, result: Result<Handed, FixFailure>, now: Instant) {
        self.running = None;
        self.finished_at = Some(now);
        match result {
            Ok(handed) => {
                self.done = true;
                self.handed = Some(handed);
            }
            Err(why) => self.failed = Some(why),
        }
    }

    /// The room launch took up an ask after the match: later asks come from the game it started, not from the
    /// fingerprint the session had before the match.
    pub(crate) fn took(&mut self) {
        self.handed = None;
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
            let mut now = progress.lock().map(|p| p.clone()).unwrap_or_default();
            now.reading = self.watch.now();
            return Some(FixView::Running(now));
        }
        self.failed.clone().map(FixView::Failed)
    }
}

/// Whether the addons a room plays with, `key`, are due to be matched by themselves: once for each `key`, the last one
/// being `matched`, and not while something `holds` them. F1 25's and F1 Manager 2024's rooms share it.
pub(super) fn match_due(key: Option<&str>, matched: Option<&str>, holds: bool) -> bool {
    !holds && key.is_some_and(|k| matched != Some(k))
}

const MB: f64 = 1024.0 * 1024.0;

/// How far the read of the player's addon files is.
pub(super) fn reading_line(r: &Reading) -> String {
    trf!(
        "Checking your addons: {done} of {total}, {read} of {whole}",
        done = r.done,
        total = r.total,
        read = size(r.bytes),
        whole = size(r.total_bytes)
    )
}

/// The addons step's line while the launcher matches: the install under way, the read of the addon files after it, or
/// the profile being made for the host's addons or, in a `career` room, the career's.
pub(crate) fn progress_line(p: &Progress, career: bool) -> String {
    if let Some(r) = &p.reading {
        return reading_line(r);
    }
    if p.total == 0 {
        return if career {
            tr("Turning on the career's addons")
        } else {
            tr("Turning on the room's addons")
        }
        .to_owned();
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
    let career = super::career::is_career(state);
    let Some(step) = state.steps.iter_mut().find(|s| s.id == "addons") else {
        return;
    };
    step.warning = false;
    match fix {
        FixView::Running(p) => {
            step.state = StepState::Active;
            step.problem = None;
            step.detail = Some(progress_line(p, career));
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
                    tr("They aren't on Discover, so get them from the host. The rest of the host's addons are already on in this room's profile.")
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
        FixView::Failed(FixFailure::Needs(names)) => {
            step.state = StepState::Failed;
            step.detail = None;
            let text = match names.as_slice() {
                [one] => trf!("This career needs {addon}", addon = one),
                _ => trf!("This career needs these {count} addons", count = names.len()),
            };
            step.problem = Some(StepProblem {
                code: ADDONS_MISSING.into(),
                text,
                detail: Some(
                    tr("Neither Discover nor the Co-op addons have them. Add them to your Library, then check again.")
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
        FixView::Failed(FixFailure::OtherCopies { names, listed }) => {
            step.state = StepState::Failed;
            step.detail = None;
            step.problem = Some(StepProblem {
                code: ADDONS_MISSING.into(),
                text: other_copies_title(names.len()),
                detail: Some(
                    if *listed {
                        tr("Everyone in the room needs the same files. Remove your copy from your Library, then check again to get Discover's. If it still differs, the host has to do the same and open the room again.")
                    } else {
                        tr("Everyone in the room needs the same files. Get the file from the host, remove your copy from your Library, add the host's, then check again. If it still differs, the host has to open the room again.")
                    }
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
                text: if career {
                    trf!("Couldn't get the career's addons: {why}", why = why)
                } else {
                    trf!("Couldn't match the host's addons: {why}", why = why)
                },
                detail: None,
                retry: Some(true),
                fix_plan: Vec::new(),
                warning: false,
            });
        }
    }
}

fn other_copies_title(count: usize) -> String {
    trn(
        count,
        "Your copy of this addon isn't the same as the host's",
        "Your copies of these addons aren't the same as the host's",
    )
}

/// Warns on the addons step, once it is done, that a guest and the host hold other files of an addon, on both
/// players' pages. A guest of a race room has stopped before this ([`FixFailure::OtherCopies`]), which its host
/// reads here; a career goes on.
pub(crate) fn note_other_copies(state: &mut SessionState) {
    let hosting = state.host;
    let managed = format!("{} ", swofty_core::updates::managed::NAME);
    let differing: Vec<(&str, Vec<String>)> = state
        .members
        .iter()
        .filter(|m| !m.me && (hosting || m.host))
        .map(|m| {
            let is_managed = |a: &str| {
                a.strip_prefix(&managed)
                    .is_some_and(|v| semver::Version::parse(v).is_ok())
            };
            let theirs = m.other_copies.iter().filter(|a| !is_managed(a));
            (m.name.as_str(), theirs.cloned().collect::<Vec<_>>())
        })
        .filter(|(_, addons)| !addons.is_empty())
        .collect();
    if differing.is_empty() {
        return;
    }
    let (text, detail, lines) = if hosting {
        let lines = differing
            .iter()
            .map(|(name, addons)| trf!("{name}: {why}", name = name, why = addons.join(", ")))
            .collect();
        (
            tr("Not everyone has the same copy of your addons").to_owned(),
            if super::career::is_career(state) {
                tr(
                    "Your partner can still play, but if the files change how the game drives, the race won't match. For the same copy, send them your file.",
                )
            } else {
                if state.room.as_ref().is_some_and(|r| r.public) {
                    tr(
                        "Their game doesn't start until everyone has the same files. Remove these addons from your Library, get them from Discover again, then open the room again.",
                    )
                } else {
                    tr("Their game doesn't start until they have the same files. Send them yours.")
                }
            },
            lines,
        )
    } else {
        let lines: Vec<String> = differing
            .iter()
            .flat_map(|(_, addons)| addons.iter().cloned())
            .collect();
        (
            other_copies_title(lines.len()),
            tr(
                "You can still play, but if the files change how the game drives, the race won't match. For the same copy, get the file from the host, remove your copy from your Library, then add the host's.",
            ),
            lines,
        )
    };
    let Some(step) = state
        .steps
        .iter_mut()
        .find(|s| s.id == "addons" && s.state == StepState::Done)
    else {
        return;
    };
    match step.problem.as_mut().filter(|p| step.warning || p.warning) {
        // The module's own comparison names what differs; what to do about it is missing there.
        Some(problem) => {
            problem.detail.get_or_insert_with(|| detail.to_owned());
        }
        None => {
            step.problem = Some(StepProblem {
                code: "addons_other_copies".into(),
                text,
                detail: Some(detail.to_owned()),
                retry: Some(false),
                fix_plan: lines.into_iter().map(|line| FixStep::Manual { line }).collect(),
                warning: true,
            });
        }
    }
    step.warning = true;
}

/// Warns on the addons step, once it is done, of the addons whose contents couldn't be compared with the host's.
pub(crate) fn note_unsure(state: &mut SessionState, unsure: &[String]) {
    let step = state
        .steps
        .iter_mut()
        .find(|s| s.id == "addons" && s.state == StepState::Done && !s.warns());
    let Some(step) = step.filter(|_| !unsure.is_empty()) else {
        return;
    };
    step.problem = Some(StepProblem {
        code: "addons_not_compared".into(),
        text: trn(
            unsure.len(),
            "Couldn't check whether your copy of this addon is the same as the host's",
            "Couldn't check whether your copies of these addons are the same as the host's",
        ),
        detail: Some(
            tr("That can't be told for mods you both imported yourselves, or while one of you is on an older version. You can still play. If the race doesn't match, get the file from the host, remove your copy from your Library, then add the host's.")
                .to_owned(),
        ),
        retry: Some(false),
        fix_plan: unsure
            .iter()
            .map(|line| FixStep::Manual { line: line.clone() })
            .collect(),
        warning: true,
    });
    step.warning = true;
}

/// Warns on the addons step, once it is done, of the player's cosmetic addons the room's game leaves off and
/// why.
pub(crate) fn note_left_off(state: &mut SessionState, left_off: &[LeftOff]) {
    if left_off.is_empty() {
        return;
    }
    let Some(step) = state
        .steps
        .iter_mut()
        .find(|s| s.id == "addons" && s.state == StepState::Done)
    else {
        return;
    };
    let fixes = barred_lines(left_off)
        .into_iter()
        .map(|line| FixStep::Manual { line });
    match step.problem.as_mut().filter(|p| step.warning || p.warning) {
        Some(problem) => problem.fix_plan.extend(fixes),
        None => {
            step.problem = Some(StepProblem {
                code: "addons_left_off".into(),
                text: left_off_title(left_off.len()),
                detail: None,
                retry: Some(false),
                fix_plan: fixes.collect(),
                warning: true,
            });
        }
    }
    step.warning = true;
}

/// In a career room the career's set, not the host's addons, is what both games play: the launcher builds it on
/// both sides, and the room server says when a player's game doesn't hold it. So the module's comparison with
/// the host's addons ("Monza 1955 and 59 more don't match the host's") is no problem there, and this drops it
/// from the addons step, the session problem and the mismatches. A step that failed on it stays as it is.
pub(crate) fn hide_career_host_mismatch(state: &mut SessionState) {
    if !super::career::is_career(state) {
        return;
    }
    let Some(step) = state.steps.iter_mut().find(|s| s.id == "addons") else {
        return;
    };
    if step.state == StepState::Failed {
        return;
    }
    let warns = step.problem.as_ref().is_some_and(|p| p.code == HOST_MISMATCH);
    let text = if warns {
        step.warning = false;
        step.problem.take().map(|p| p.text)
    } else {
        None
    };
    let host_words = |said: &str| said.trim().trim_end_matches('.').ends_with("match the host's");
    if state
        .problem
        .as_ref()
        .is_some_and(|p| text.as_deref().is_some_and(|t| repeats(&p.text, t)) || host_words(&p.text))
    {
        state.problem = None;
    }
    state.mismatches.clear();
}

/// The problem code of the module's comparison with the host's addons.
const HOST_MISMATCH: &str = "addons_differ";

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

/// What a match built: the room or career profile's fingerprint, the lines of what it changed, and the
/// player's cosmetic addons it left off.
pub(crate) struct Built {
    pub(crate) local: Local,
    pub(crate) lines: Vec<String>,
    pub(crate) left_off: Vec<LeftOff>,
    /// The addons whose contents one side didn't name, as "name version".
    pub(crate) unsure: Vec<String>,
    /// Why the room's game doesn't start with what the match built.
    pub(crate) stopped: Option<FixFailure>,
}

/// The Addon Browser's listing a match goes by.
pub(super) struct Listing {
    pub(super) addons: Option<Vec<catalog::Addon>>,
    /// Read for this match, not saved a moment before it.
    pub(super) now: bool,
}

impl Listing {
    fn read(root: &Path) -> Self {
        match catalog::recent(root) {
            Some((addons, _)) => Self {
                addons: Some(addons),
                now: false,
            },
            None => Self {
                addons: matching::listing_now(root),
                now: true,
            },
        }
    }

    /// The listing to check the player's own addons against.
    fn for_installed(&self, store: &Store) -> Option<Vec<catalog::Addon>> {
        if self.now {
            self.addons.clone()
        } else {
            matching::listing_for_installed(store)
        }
    }
}

/// What a match installs from.
pub(super) struct Planned {
    _writer: std::sync::MutexGuard<'static, ()>,
    pub(super) latest: Vec<catalog::Addon>,
    pub(super) plan: Plan,
}

/// Plans a match with the host's or the career's `addons` with `plan`, from what is installed and `listing`, with the
/// addons only career rooms list (`room`). What a saved listing doesn't have may have been published since, so it is
/// read again with `fetch` for that, while no other match waits for this one.
#[allow(clippy::too_many_arguments)]
pub(super) fn planned(
    store: &Store,
    game: Option<&swofty_core::install::Game>,
    job: &MatchJob,
    listing: &mut Listing,
    addons: &[HostAddon],
    room: &[catalog::Addon],
    plan: impl Fn(&Own) -> Plan,
    fetch: impl Fn() -> Option<Vec<catalog::Addon>>,
) -> Result<Planned, String> {
    loop {
        let writer = job.enter()?;
        let mut own = Own::read(store, game).map_err(|e| e.to_string())?;
        own.catalog = matching::with_room_addons(listing.addons.clone().unwrap_or_default(), room.to_vec());
        if listing.now || !matching::may_be_listed_since(addons, &own) {
            return Ok(Planned {
                _writer: writer,
                plan: plan(&own),
                latest: own.catalog,
            });
        }
        drop(writer);
        if let Some(addons) = fetch() {
            listing.addons = Some(addons);
        }
        listing.now = true;
    }
}

/// Installs what the host's addons need from the Addon Browser, builds the room profile and reads its
/// fingerprint, off the UI thread. `own_profile` gives only the player's cosmetic addons.
pub(crate) fn run(
    store: &Store,
    own_profile: &str,
    dir: &Path,
    host: &HostPrint,
    career_room: bool,
    job: &MatchJob,
    watch: &ReadWatch,
) -> Result<Built, FixFailure> {
    let mut listing = Listing::read(&store.root);
    if listing.addons.is_none() {
        return Err(tr("Discover can't be reached").to_owned().into());
    }
    let game =
        swofty_core::install::Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let Planned {
        _writer,
        latest,
        plan,
    } = planned(
        store,
        Some(&game),
        job,
        &mut listing,
        &host.addons,
        &[],
        |own| matching::plan_for(host, own),
        || matching::listing_now(&store.root),
    )?;
    let missing = missing_addons(&plan.blockers)?;
    if !missing.is_empty() {
        return Err(FixFailure::Missing(missing));
    }
    let launcher = swofty_core::updates::release::current_version();
    matching::install_all(
        &plan,
        &latest,
        &launcher,
        &|addon, v, bytes| {
            job.current()?;
            matching::install_listed(store, &latest, addon, v, &|name, at| job.keep(name, at), bytes)
        },
        &|p| job.report(p),
    )?;
    job.current()?;
    let own_listing = || listing.for_installed(store);
    let (_, left_off) = matching::write_room_profile(
        store,
        &host.addons,
        &host.options,
        own_profile,
        own_listing,
        watch,
    )
    .map_err(|e| e.to_string())?;
    let mut lines = replace_lines(&plan);
    lines.extend(barred_lines(&left_off));
    job.current()?;
    lines.extend(seed_room_saves(store, own_profile, &game));
    let local = read_local(store, ROOM_PROFILE, dir, watch)?;
    let compared = matching::compare_copies(&host.addons, &local.fingerprint);
    let warns_only = career_room || !copy_check();
    let stopped = judge_copies(&compared.differing, warns_only, |h| {
        matching::listing(&latest, h, &launcher).is_ok()
    });
    Ok(Built {
        local,
        lines,
        left_off,
        unsure: copy_names(&compared.unsure),
        stopped,
    })
}

/// Whether copies that differ stop a race room's game: `SWOFTY_COPY_CHECK=0` turns that off, for an addon whose
/// contents come out wrong.
fn copy_check() -> bool {
    std::env::var_os("SWOFTY_COPY_CHECK").is_none_or(|v| v != "0")
}

fn copy_names(addons: &[HostAddon]) -> Vec<String> {
    addons
        .iter()
        .map(|h| format!("{} {}", h.name, h.version))
        .collect()
}

/// Why a race room's game doesn't start with the addons the host's copies are `differing` from: everyone plays the
/// same ones. A room that `warns_only` starts anyway: a career without a set plays the host's addons too and has to
/// stay open to both, and [`copy_check`] can be off. `listed` says whether the Addon Browser has the host's copy.
pub(crate) fn judge_copies(
    differing: &[HostAddon],
    warns_only: bool,
    listed: impl Fn(&HostAddon) -> bool,
) -> Option<FixFailure> {
    (!warns_only && !differing.is_empty()).then(|| FixFailure::OtherCopies {
        names: copy_names(differing),
        listed: differing.iter().all(listed),
    })
}

/// Fills the room profile's saves store once from the player's own profile's, so a room starts with the
/// controller and wheel setup the player plays with instead of the game copy's own save, which a profile on
/// launcher saves never writes. A store with files is never touched.
pub(super) fn seed_room_saves(
    store: &Store,
    own_profile: &str,
    game: &swofty_core::install::Game,
) -> Option<String> {
    use swofty_core::saves::launcher::{Seeded, seed_from_stores};
    if own_profile == ROOM_PROFILE || !store.profile(own_profile).is_ok_and(|p| p.launcher_saves) {
        return None;
    }
    let copy = swofty_core::install::Source::detect(&game.dir);
    let now = swofty_core::catalog::now_secs();
    match seed_from_stores(&store.root, ROOM_PROFILE, &[own_profile], copy, now) {
        Ok((Some(from), Seeded::Copied { files, .. })) => {
            Some(format!("The room's saves start from {from}'s ({files} files)"))
        }
        Ok(_) => None,
        Err(e) => Some(format!("The room's saves couldn't be filled: {e}")),
    }
}

/// Where a career profile's saves come from the first time it is played: the store this player last played a
/// room career on, then their own profile's. The host played their own profile, a partner the room profile.
pub(crate) fn seed_sources(host: bool, own_profile: &str) -> [&str; 2] {
    if host {
        [own_profile, ROOM_PROFILE]
    } else {
        [ROOM_PROFILE, own_profile]
    }
}

/// Installs what a career's `set` needs from the Addon Browser and the career rooms' list (`room_addons`),
/// builds the career profile, fills its empty saves store from the one this player last played a room career
/// on, and reads its fingerprint, off the UI thread. `own_profile` gives only the player's cosmetic addons.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_career(
    store: &Store,
    own_profile: &str,
    dir: &Path,
    set: &CareerProfile,
    left_out: &[String],
    host: bool,
    room_addons: Vec<catalog::Addon>,
    calendar: Result<CareerCalendar, String>,
    job: &MatchJob,
    watch: &ReadWatch,
) -> Result<Built, FixFailure> {
    let mut listing = Listing::read(&store.root);
    if listing.addons.is_none() && room_addons.is_empty() {
        return Err(tr("Discover can't be reached").to_owned().into());
    }
    let game =
        swofty_core::install::Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let Planned {
        _writer,
        latest,
        plan,
    } = planned(
        store,
        Some(&game),
        job,
        &mut listing,
        &set.addons,
        &room_addons,
        |own| matching::career_plan(set, own),
        || matching::listing_now(&store.root),
    )?;
    let needs = missing_addons(&plan.blockers)?;
    if !needs.is_empty() {
        return Err(FixFailure::Needs(needs));
    }
    let launcher = swofty_core::updates::release::current_version();
    matching::install_all(
        &plan,
        &latest,
        &launcher,
        &|addon, v, bytes| {
            job.current()?;
            matching::install_listed(store, &latest, addon, v, &|name, at| job.keep(name, at), bytes)
        },
        &|p| job.report(p),
    )?;
    job.current()?;
    let (calendar, unread) = match calendar {
        Ok(calendar) => (calendar, None),
        Err(why) => (CareerCalendar::default(), Some(why)),
    };
    let (played, left_off) =
        matching::write_career_profile(store, set, left_out, calendar, own_profile, || {
            listing.for_installed(store)
        })
        .map_err(|e| e.to_string())?;
    let mut lines = replace_lines(&plan);
    if let Some(why) = unread {
        // Without the calendar this PC could leave other tracks out than the partner's.
        if tracks_may_not_fit(store, &played).map_err(|e| e.to_string())? {
            diag::line(format!("launcher: the career's calendar couldn't be read: {why}"));
            return Err(tr("the career's calendar couldn't be read from the room server")
                .to_owned()
                .into());
        }
        diag::line(format!(
            "launcher: the career's calendar couldn't be read, which changes nothing: its tracks all fit ({why})"
        ));
    }
    lines.extend(barred_lines(&left_off));
    job.current()?;
    lines.extend(seed_saves(store, own_profile, host, &game));
    let local = read_local(store, CAREER_PROFILE, dir, watch)?;
    Ok(Built {
        local,
        lines,
        left_off,
        unsure: Vec::new(),
        stopped: None,
    })
}

/// How the room server answers a player who isn't in the career yet.
const NOT_IN_CAREER: &str = "you are in no career with that id";

/// The career's calendar from `read`, tried again twice, so a short break of the connection stops no build. A room
/// server that tells a guest nothing of a career they aren't in yet leaves the calendar empty.
pub(crate) fn read_calendar(
    read: impl Fn() -> Result<CareerCalendar, String>,
    sleep: impl Fn(Duration),
) -> Result<CareerCalendar, String> {
    let mut last = String::new();
    for wait in [0, 1, 3] {
        sleep(Duration::from_secs(wait));
        match read() {
            Err(why) if why.contains(NOT_IN_CAREER) => {
                diag::line("launcher: the career's calendar isn't shown before this player is in the career");
                return Ok(CareerCalendar::default());
            }
            Err(why) => last = why,
            calendar => return calendar,
        }
    }
    Err(last)
}

/// Whether the tracks of `profile`'s addons can be more than the game's track lists hold.
fn tracks_may_not_fit(store: &Store, profile: &swofty_core::profile::Profile) -> swofty_core::Result<bool> {
    let on: Vec<String> = profile.enabled().map(str::to_owned).collect();
    let added = swofty_core::tracks::added_count(store, &on, &store.addons()?);
    Ok(swofty_core::tracks::may_fill_track_lists(added))
}

/// Fills the career profile's saves store once, from the first of [`seed_sources`] that holds a save, so a
/// career played before keeps the driver it was played with. A store with files is never touched, and with
/// no source the game session fills it from the game's own save.
fn seed_saves(
    store: &Store,
    own_profile: &str,
    host: bool,
    game: &swofty_core::install::Game,
) -> Option<String> {
    use swofty_core::saves::launcher::{Seeded, seed_from_stores};
    let copy = swofty_core::install::Source::detect(&game.dir);
    let sources: Vec<&str> = seed_sources(host, own_profile)
        .into_iter()
        .filter(|name| *name == ROOM_PROFILE || store.profile(name).is_ok_and(|p| p.launcher_saves))
        .collect();
    let now = swofty_core::catalog::now_secs();
    match seed_from_stores(&store.root, CAREER_PROFILE, &sources, copy, now) {
        Ok((Some(from), Seeded::Copied { files, .. })) => {
            Some(format!("The career's saves start from {from}'s ({files} files)"))
        }
        Ok((_, Seeded::NotEmpty)) => None,
        Ok(_) => Some("The career's saves start from the game's own save".to_owned()),
        Err(e) => Some(format!("The career's saves couldn't be filled: {e}")),
    }
}
