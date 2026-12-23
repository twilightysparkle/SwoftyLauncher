use swofty_core::diagnostics::start_memory::Shortage;
use swofty_core::session::SessionRecord;
use swofty_i18n::{tr, trf};

use crate::dialogs::crash::CrashView;

/// The line about memory before Play: `ran_out` is whether the last start ended for lack of it, `short` what is
/// missing now.
pub(crate) fn line(ran_out: bool, short: Option<&Shortage>) -> Option<String> {
    let drive = short.and_then(|s| s.full_drive);
    let page_file = short.is_some_and(|s| s.page_file);
    match (ran_out, drive) {
        (true, Some(drive)) => Some(trf!(
            "The last start ran out of memory. Free up space on drive {drive}: before you start.",
            drive = drive
        )),
        (true, None) => Some(
            tr("The last start ran out of memory. Close other programs, or let Windows manage the page file.")
                .to_owned(),
        ),
        (false, Some(drive)) if page_file => Some(trf!(
            "The page file has no room to grow. Free up space on drive {drive}: before you start.",
            drive = drive
        )),
        (false, None) if page_file => Some(
            tr("The page file is too small for this game. Let Windows manage the page file before you start.")
                .to_owned(),
        ),
        (false, Some(drive)) => Some(trf!(
            "Windows is almost out of memory. Free up space on drive {drive}: before you start.",
            drive = drive
        )),
        (false, None) => short.map(|_| {
            tr("Windows is almost out of memory. Close other programs before you start.").to_owned()
        }),
    }
}

/// The two lines beside Play of a game that is ready: what `failed` last time keeps the first one and `memory`
/// goes under it; without a failure `memory` stands in for `ready`.
pub(crate) fn beside(
    memory: Option<String>,
    failed: Option<String>,
    ready: impl FnOnce() -> String,
) -> (String, Option<String>) {
    match (failed, memory) {
        (Some(failed), memory) => (failed, memory),
        (None, Some(memory)) => (memory, None),
        (None, None) => (ready(), None),
    }
}

/// Whether the crash in `view` was for lack of memory and no start since ended well; `latest` is the newest session.
pub(crate) fn ran_out(view: &CrashView, latest: Option<&SessionRecord>) -> bool {
    let ended_well = latest
        .is_some_and(|s| s.dir != view.dir && !s.crashed() && (s.end.is_some() || s.exit_code.is_some()));
    view.crashed && !ended_well && view.diagnosis.as_ref().is_some_and(|d| d.windows_ran_out())
}

#[cfg(test)]
mod tests {
    use super::*;
    use swofty_core::diagnostics::known_problems::Diagnosis;
    use swofty_core::game::GameId;

    fn short(full_drive: Option<char>) -> Shortage {
        Shortage {
            game: GameId::F1_25,
            full_drive,
            page_file: false,
        }
    }

    fn small_page_file(full_drive: Option<char>) -> Shortage {
        Shortage {
            page_file: true,
            ..short(full_drive)
        }
    }

    #[test]
    fn with_memory_free_the_page_file_is_named() {
        assert_eq!(
            line(false, Some(&small_page_file(None))).as_deref(),
            Some(
                "The page file is too small for this game. Let Windows manage the page file before you start."
            )
        );
        assert_eq!(
            line(false, Some(&small_page_file(Some('C')))).as_deref(),
            Some("The page file has no room to grow. Free up space on drive C: before you start.")
        );
    }

    #[test]
    fn what_failed_last_time_stays_above_the_memory_line() {
        let own = |s: &str| Some(s.to_owned());
        let ready = || "ready".to_owned();
        assert_eq!(
            beside(own("memory"), own("failed"), ready),
            ("failed".into(), own("memory"))
        );
        assert_eq!(beside(None, own("failed"), ready), ("failed".into(), None));
        assert_eq!(beside(own("memory"), None, ready), ("memory".into(), None));
        assert_eq!(beside(None, None, ready), ("ready".into(), None));
    }

    #[test]
    fn a_full_drive_is_named_and_otherwise_programs_are_to_be_closed() {
        assert_eq!(line(false, None), None);
        assert_eq!(
            line(false, Some(&short(Some('C')))).as_deref(),
            Some("Windows is almost out of memory. Free up space on drive C: before you start.")
        );
        assert_eq!(
            line(false, Some(&short(None))).as_deref(),
            Some("Windows is almost out of memory. Close other programs before you start.")
        );
    }

    #[test]
    fn a_last_start_that_ran_out_is_told_whatever_is_free_now() {
        let general =
            "The last start ran out of memory. Close other programs, or let Windows manage the page file.";
        assert_eq!(line(true, None).as_deref(), Some(general));
        assert_eq!(line(true, Some(&short(None))).as_deref(), Some(general));
        assert_eq!(
            line(true, Some(&short(Some('D')))).as_deref(),
            Some("The last start ran out of memory. Free up space on drive D: before you start.")
        );
    }

    fn view(title: &str) -> CrashView {
        CrashView {
            dir: "one".into(),
            diagnosis: Some(Diagnosis {
                id: "windows_out_of_memory",
                title: title.to_owned(),
                what: String::new(),
                steps: Vec::new(),
            }),
            crashed: true,
            summary: String::new(),
            auto: None,
        }
    }

    fn session(dir: &str, exit_code: Option<i32>) -> SessionRecord {
        SessionRecord {
            dir: dir.into(),
            request_id: None,
            started: None,
            ended: None,
            exit_code,
            end: None,
        }
    }

    #[test]
    fn a_start_that_ended_well_takes_the_line_away() {
        let v = view("Windows ran out of memory");
        assert!(ran_out(&v, None));
        assert!(ran_out(&v, Some(&session("one", Some(-1073740791)))));
        assert!(ran_out(&v, Some(&session("two", None))));
        assert!(!ran_out(&v, Some(&session("two", Some(0)))));
    }

    #[test]
    fn only_a_proven_shortage_counts() {
        assert!(!ran_out(
            &view("F1 25 couldn't allocate memory for graphics"),
            None
        ));
    }
}
