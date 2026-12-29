use swofty_core::diagnostics::start_memory::{Level, Shortage};
use swofty_core::session::SessionRecord;
use swofty_i18n::{tr, trf, trn};

use crate::dialogs::crash::CrashView;

/// What to say about memory before Play. It never keeps Play from starting the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MemoryLine {
    pub headline: String,
    pub help: String,
    /// A hint that gives way to anything else there is to say.
    pub quiet: bool,
}

/// `days_up` is for how many days Windows has gone without a restart, None for a few.
fn help(short: Option<&Shortage>, days_up: Option<u64>) -> String {
    let close = match short {
        Some(s) if s.full_drive.is_some() => trf!(
            "Close your browser and other programs, free up space on drive {drive}: and let Windows manage the page file.",
            drive = s.full_drive.unwrap_or_default()
        ),
        Some(s) if !s.page_file => tr("Close your browser and other programs before you start.").to_owned(),
        _ => tr("Close your browser and other programs, and let Windows manage the page file.").to_owned(),
    };
    let Some(days) = days_up else {
        return close;
    };
    let restart = trn(
        days as usize,
        "Windows hasn't restarted in {count} day. Choosing Restart in the Start menu can free up memory.",
        "Windows hasn't restarted in {count} days. Choosing Restart in the Start menu can free up memory.",
    );
    [restart, close].join(" ")
}

/// The lines about memory before Play: `ran_out` is whether the last start ended for lack of it, `short` what is
/// missing now and `days_up` for how many days Windows has gone without a restart, None for a few.
pub(crate) fn line(ran_out: bool, short: Option<&Shortage>, days_up: Option<u64>) -> Option<MemoryLine> {
    let headline = match (ran_out, short) {
        (false, None) => return None,
        (true, None) => tr("The last start ran out of memory.").to_owned(),
        (true, Some(s)) => trf!(
            "The last start ran out of memory. About {left} GB is left now, and this game can use {need} GB or more.",
            left = s.left_gb,
            need = s.need_gb
        ),
        (false, Some(s)) if s.level == Level::Short => trf!(
            "Not enough memory: about {left} GB is left, and this game needs at least {need} GB.",
            left = s.left_gb,
            need = s.need_gb
        ),
        (false, Some(s)) => trf!(
            "Memory could get tight: about {left} GB is left, and this game can use {need} GB or more.",
            left = s.left_gb,
            need = s.need_gb
        ),
    };
    Some(MemoryLine {
        headline,
        help: help(short, days_up),
        quiet: !ran_out && short.is_some_and(|s| s.level == Level::Tight),
    })
}

/// The two lines beside Play of a game that is ready: what `failed` last time keeps the first one and `memory`
/// goes under it; without a failure `memory` stands in for `ready`.
pub(crate) fn beside(
    memory: Option<MemoryLine>,
    failed: Option<String>,
    ready: impl FnOnce() -> String,
) -> (String, Option<String>) {
    match (failed, memory) {
        (Some(failed), memory) => (failed, memory.map(|m| m.headline)),
        (None, Some(memory)) => (memory.headline, Some(memory.help)),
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
            level: Level::Short,
            left_gb: 9,
            need_gb: 13,
            full_drive,
            page_file: false,
        }
    }

    fn tight() -> Shortage {
        Shortage {
            level: Level::Tight,
            left_gb: 16,
            need_gb: 17,
            ..short(Some('C'))
        }
    }

    #[test]
    fn too_little_memory_is_a_warning_with_the_figures() {
        assert_eq!(line(false, None, None), None);
        let l = line(false, Some(&short(None)), None).unwrap();
        assert_eq!(
            l.headline,
            "Not enough memory: about 9 GB is left, and this game needs at least 13 GB."
        );
        assert_eq!(l.help, "Close your browser and other programs before you start.");
        assert!(!l.quiet);
    }

    #[test]
    fn a_tight_fit_is_a_quiet_line_with_the_figures() {
        let l = line(false, Some(&tight()), None).unwrap();
        assert_eq!(
            l.headline,
            "Memory could get tight: about 16 GB is left, and this game can use 17 GB or more."
        );
        assert!(l.quiet);
    }

    #[test]
    fn a_risky_start_says_the_same_as_a_tight_one_but_is_not_quiet() {
        let risky = Shortage {
            level: Level::Risky,
            left_gb: 14,
            ..tight()
        };
        let l = line(false, Some(&risky), None).unwrap();
        assert_eq!(
            l.headline,
            "Memory could get tight: about 14 GB is left, and this game can use 17 GB or more."
        );
        assert!(!l.quiet);
    }

    #[test]
    fn a_full_drive_and_a_small_page_file_are_named() {
        assert_eq!(
            line(false, Some(&short(Some('C'))), None).unwrap().help,
            "Close your browser and other programs, free up space on drive C: and let Windows manage the page file."
        );
        let small = Shortage {
            page_file: true,
            ..short(None)
        };
        assert_eq!(
            line(false, Some(&small), None).unwrap().help,
            "Close your browser and other programs, and let Windows manage the page file."
        );
    }

    #[test]
    fn windows_without_a_restart_for_days_is_told_to_restart_first() {
        let l = line(false, Some(&short(None)), Some(15)).unwrap();
        assert_eq!(
            l.help,
            "Windows hasn't restarted in 15 days. Choosing Restart in the Start menu can free up memory. \
             Close your browser and other programs before you start."
        );
        assert_eq!(line(false, None, Some(15)), None, "enough memory says nothing");
        let l = line(true, None, Some(4)).unwrap();
        assert!(l.help.starts_with("Windows hasn't restarted in 4 days."));
    }

    #[test]
    fn what_failed_last_time_stays_above_the_memory_line() {
        let own = |s: &str| Some(s.to_owned());
        let ready = || "ready".to_owned();
        let memory = || {
            Some(MemoryLine {
                headline: "memory".into(),
                help: "help".into(),
                quiet: false,
            })
        };
        assert_eq!(
            beside(memory(), own("failed"), ready),
            ("failed".into(), own("memory"))
        );
        assert_eq!(beside(None, own("failed"), ready), ("failed".into(), None));
        assert_eq!(beside(memory(), None, ready), ("memory".into(), own("help")));
        assert_eq!(beside(None, None, ready), ("ready".into(), None));
    }

    #[test]
    fn a_last_start_that_ran_out_is_told_whatever_is_free_now() {
        let l = line(true, None, None).unwrap();
        assert_eq!(l.headline, "The last start ran out of memory.");
        assert_eq!(
            l.help,
            "Close your browser and other programs, and let Windows manage the page file."
        );
        let l = line(true, Some(&tight()), None).unwrap();
        assert_eq!(
            l.headline,
            "The last start ran out of memory. About 16 GB is left now, and this game can use 17 GB or more."
        );
        assert!(l.help.contains("drive C:"));
        assert!(!l.quiet);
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
            not_responding: false,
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
            gpu_memory: None,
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
