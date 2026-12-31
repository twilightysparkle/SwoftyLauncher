//! The second look at the Windows events for a game that was closed while it wasn't responding: Windows writes its hang
//! entry some time after the game is gone.

use std::time::Duration;

use super::collect::EVENTS_FILE;
use super::{Bundle, Entry, now_secs};
use crate::diagnostics::ea_launch::{application_events, hang_wait};

/// The wait between two looks, and how many there are at most.
const STEP: Duration = Duration::from_secs(10);
const LOOKS: usize = 5;

/// How the events are read again: the reader, the wait before each look and the clock in Unix seconds.
pub struct EventLook<'a> {
    pub read: &'a dyn Fn() -> Result<String, String>,
    pub wait: &'a dyn Fn(Duration),
    pub now: &'a dyn Fn() -> f64,
}

impl EventLook<'static> {
    pub fn real() -> Self {
        Self {
            read: &application_events,
            wait: &std::thread::sleep,
            now: &|| now_secs() as f64,
        }
    }
}

impl Bundle {
    /// Reads the Windows events again every few seconds until they have the hang entry of the game that ended at
    /// `ended`, or it had its time, and says so in summary.txt. True when it looked at all. Blocks, so the caller keeps
    /// the zip first.
    pub fn look_for_hang(&mut self, ended: f64, look: &EventLook) -> bool {
        let mut said = None;
        for _ in 0..LOOKS {
            let known = self.entries.iter().position(|e| e.path == EVENTS_FILE);
            let text = known.map_or_else(String::new, |i| {
                String::from_utf8_lossy(&self.entries[i].data).into_owned()
            });
            let Some(left) = hang_wait(&text, ended, (look.now)()) else {
                break;
            };
            (look.wait)(left.min(STEP));
            let text = match (look.read)() {
                Ok(text) => text,
                Err(e) => {
                    said = Some(format!("a later look failed: {e}"));
                    break;
                }
            };
            let again = format!(
                "read again {} s after F1 25 ended",
                ((look.now)() - ended).max(0.0) as u64
            );
            let mut entry = Entry {
                path: EVENTS_FILE.into(),
                data: text.into_bytes(),
                note: Some(again.clone()),
            };
            super::user_folder::clean(&mut entry, &super::user_folder::this_user());
            match known {
                Some(i) => self.entries[i] = entry,
                None => self.entries.push(entry),
            }
            said = Some(again);
        }
        let Some(said) = said else {
            return false;
        };
        if let Some(summary) = self.entries.iter_mut().find(|e| e.path == "summary.txt") {
            summary
                .data
                .extend(format!("\n{EVENTS_FILE}: {said}\n").into_bytes());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    const HANG: &str =
        "Event[0]\n  Source: Application Hang\n  Date: 1970-01-12T13:46:52.0000000Z\nF1_25.exe\n";
    const ENDED: f64 = 1_000_000.0;

    fn bundle(events: Option<&str>) -> Bundle {
        Bundle {
            stem: "swofty-logs-t-20261227-053319".into(),
            name: "t".into(),
            message: "help".into(),
            launcher: "1.13.57".into(),
            os: "Windows".into(),
            game: "1.17.0".into(),
            entries: events
                .map(|e| Entry {
                    path: EVENTS_FILE.into(),
                    data: e.into(),
                    note: None,
                })
                .into_iter()
                .chain([Entry {
                    path: "summary.txt".into(),
                    data: "summary".into(),
                    note: None,
                }])
                .collect(),
            skipped: Vec::new(),
            automatic: true,
        }
    }

    fn summary(b: &Bundle) -> String {
        let entry = b.entries.iter().find(|e| e.path == "summary.txt").unwrap();
        String::from_utf8(entry.data.clone()).unwrap()
    }

    /// Runs the looks on a clock that only the wait moves: the bundle, whether it looked and the waits in seconds.
    fn run(first: Option<&str>, after: f64, answers: &[Result<&str, &str>]) -> (Bundle, bool, Vec<u64>) {
        let mut b = bundle(first);
        let (now, waits, at) = (Cell::new(ENDED + after), RefCell::new(Vec::new()), Cell::new(0));
        let looked = b.look_for_hang(
            ENDED,
            &EventLook {
                read: &|| {
                    let answer = answers[at.get().min(answers.len() - 1)];
                    at.set(at.get() + 1);
                    answer.map(str::to_owned).map_err(str::to_owned)
                },
                wait: &|d| {
                    waits.borrow_mut().push(d.as_secs());
                    now.set(now.get() + d.as_secs_f64());
                },
                now: &|| now.get(),
            },
        );
        (b, looked, waits.into_inner())
    }

    #[test]
    fn looks_again_until_the_hang_entry_is_there() {
        let (b, looked, waits) = run(Some("none"), 5.0, &[Ok("none"), Ok(HANG)]);
        assert!(looked);
        assert_eq!(waits, [10, 10]);
        assert_eq!(b.entries.len(), 2);
        assert_eq!(b.entries[0].data, HANG.as_bytes());
        assert_eq!(
            b.entries[0].note.as_deref(),
            Some("read again 25 s after F1 25 ended")
        );
        assert!(summary(&b).ends_with("events.txt: read again 25 s after F1 25 ended\n"));
    }

    #[test]
    fn an_entry_that_is_there_or_had_its_time_is_not_waited_for() {
        for (first, after) in [(HANG, 5.0), ("none", 61.0)] {
            let (b, looked, waits) = run(Some(first), after, &[Ok(HANG)]);
            assert!(!looked && waits.is_empty());
            assert_eq!(summary(&b), "summary");
        }
    }

    #[test]
    fn gives_up_after_a_few_looks_or_a_failed_one() {
        assert_eq!(run(Some("none"), 0.0, &[Ok("none")]).2, [10, 10, 10, 10, 10]);
        assert_eq!(run(Some("none"), 45.0, &[Ok("none")]).2, [10, 5]);
        let (b, looked, waits) = run(Some("none"), 0.0, &[Err("it took too long")]);
        assert!(looked);
        assert_eq!(waits, [10]);
        assert_eq!(b.entries[0].data, b"none");
        assert!(summary(&b).contains("a later look failed: it took too long"));
        assert_eq!(run(None, 0.0, &[Ok(HANG)]).0.entries.len(), 2);
    }
}
