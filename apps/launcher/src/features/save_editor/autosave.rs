//! The DB Editor writes every edit to the save by itself: a moment after the last edit, and at once before the game
//! starts, the page is left or the launcher closes. The first write of a session keeps the file it replaces in the
//! backups; the writes after it don't, so the backup is the save as it was when it was opened.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use swofty_i18n::{tr, trf};

pub(crate) const DEBOUNCE: Duration = Duration::from_millis(800);

pub(crate) const POLL: Duration = Duration::from_millis(60);

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Default)]
pub(crate) struct Autosave {
    due: Option<Instant>,
    seen: u64,
    pub(crate) session: Option<PathBuf>,
    pub(crate) failed: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tick {
    Idle,
    Wait,
    Write,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Saved,
    Saving,
    Blocked(&'static str),
    Failed(String),
}

impl Autosave {
    pub(crate) fn edited(&mut self, revision: u64, dirty: bool, now: Instant) -> bool {
        if revision == self.seen {
            return false;
        }
        self.seen = revision;
        if !dirty {
            self.due = None;
            return false;
        }
        self.due = Some(now + DEBOUNCE);
        self.failed = None;
        true
    }

    pub(crate) fn tick(&self, now: Instant, dirty: bool, editable: bool) -> Tick {
        match (self.due, dirty) {
            (None, _) | (_, false) => Tick::Idle,
            (Some(due), _) if now < due => Tick::Wait,
            _ if !editable => Tick::Blocked,
            _ => Tick::Write,
        }
    }

    pub(crate) fn written(&mut self) {
        self.due = None;
        self.failed = None;
    }

    pub(crate) fn failed(&mut self, why: String) {
        self.due = None;
        self.failed = Some(why);
    }

    pub(crate) fn status(&self, dirty: bool, saving: bool, why: Option<&'static str>) -> Status {
        match (&self.failed, saving, dirty, why) {
            (Some(e), _, true, _) => Status::Failed(e.clone()),
            (_, true, _, _) => Status::Saving,
            (_, _, true, Some(why)) => Status::Blocked(why),
            (_, _, true, None) => Status::Saving,
            _ => Status::Saved,
        }
    }
}

impl Status {
    pub(crate) fn text(&self) -> String {
        match self {
            Status::Saved => tr("Saved").to_owned(),
            Status::Saving => tr("Saving…").to_owned(),
            Status::Blocked(why) => trf!("Not saved: {why}", why = why),
            Status::Failed(e) => trf!("Couldn't save: {e}", e = e),
        }
    }

    pub(crate) fn trouble(&self) -> bool {
        matches!(self, Status::Blocked(_) | Status::Failed(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_write_waits_for_a_quiet_moment_after_the_last_edit() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut auto = Autosave::default();
        assert_eq!(auto.tick(t, false, true), Tick::Idle);
        assert!(auto.edited(1, true, t));
        assert_eq!(auto.tick(at(100), true, true), Tick::Wait);
        assert!(auto.edited(2, true, at(500)));
        assert_eq!(
            auto.tick(at(500) + DEBOUNCE - Duration::from_millis(1), true, true),
            Tick::Wait,
            "a later edit pushes the write back"
        );
        assert_eq!(auto.tick(at(500) + DEBOUNCE, true, true), Tick::Write);
        assert!(
            !auto.edited(2, true, at(2000)),
            "the same revision is no new edit"
        );
    }

    #[test]
    fn a_write_that_cannot_happen_waits_and_a_clean_career_needs_none() {
        let t = Instant::now();
        let mut auto = Autosave::default();
        auto.edited(1, true, t);
        let later = t + DEBOUNCE;
        assert_eq!(auto.tick(later, true, false), Tick::Blocked);
        assert_eq!(auto.tick(later, false, true), Tick::Idle);
        auto.written();
        assert_eq!(auto.tick(later, true, true), Tick::Idle);
    }

    #[test]
    fn edits_taken_back_to_nothing_cancel_the_write() {
        let t = Instant::now();
        let mut auto = Autosave::default();
        auto.edited(1, true, t);
        assert!(!auto.edited(2, false, t));
        assert_eq!(auto.tick(t + DEBOUNCE, false, true), Tick::Idle);
    }

    #[test]
    fn a_failed_write_is_not_retried_until_the_next_edit() {
        let t = Instant::now();
        let mut auto = Autosave::default();
        auto.edited(1, true, t);
        auto.failed("disk full".into());
        assert_eq!(auto.tick(t + DEBOUNCE, true, true), Tick::Idle);
        assert_eq!(auto.status(true, false, None), Status::Failed("disk full".into()));
        assert!(auto.edited(2, true, t));
        assert_eq!(auto.status(true, false, None), Status::Saving);
    }

    #[test]
    fn the_status_says_why_edits_wait() {
        let auto = Autosave::default();
        assert_eq!(auto.status(false, false, None), Status::Saved);
        assert_eq!(auto.status(false, false, Some("Close the game")), Status::Saved);
        assert_eq!(auto.status(true, false, None), Status::Saving);
        assert_eq!(auto.status(false, true, None), Status::Saving);
        assert_eq!(
            auto.status(true, false, Some("Close the game")),
            Status::Blocked("Close the game")
        );
        assert!(Status::Blocked("x").trouble());
        assert!(!Status::Saving.trouble());
    }
}
