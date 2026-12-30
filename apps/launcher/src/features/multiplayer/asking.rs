//! Asks something of another thread each second without letting the window wait long for it: the F1 Manager 2024 room
//! module answers at once as a rule, but not while it waits for the server itself.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(super) struct Asking<T> {
    /// The question that took too long.
    late: Option<Question<T>>,
}

struct Question<T> {
    asked: Instant,
    hear: Receiver<T>,
    /// Something was done since that its answer may not know of.
    outdated: bool,
}

impl<T> Default for Asking<T> {
    fn default() -> Self {
        Self { late: None }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Heard<T> {
    Said(T),
    /// No answer within the limit, for the first time since the last one.
    Late,
    /// Still none; nothing was asked again.
    Waiting,
}

impl<T: Send + 'static> Asking<T> {
    /// What `ask` says, if it does within `limit`. A question that took longer is let finish before the next. Its answer
    /// is taken then, instead of asking again, while it was asked less than `good_for` ago and isn't
    /// [outdated](Self::outdate). `after` hears how long it took.
    pub(super) fn ask(
        &mut self,
        limit: Duration,
        good_for: Duration,
        after: impl FnOnce(Duration),
        ask: impl FnOnce() -> T + Send + 'static,
    ) -> Heard<T> {
        if let Some(late) = &self.late {
            let said = late.hear.try_recv();
            if matches!(said, Err(TryRecvError::Empty)) {
                return Heard::Waiting;
            }
            let took = late.asked.elapsed();
            let good = !late.outdated && took < good_for;
            after(took);
            self.late = None;
            if let Ok(said) = said
                && good
            {
                return Heard::Said(said);
            }
        }
        let (tell, hear) = mpsc::channel();
        let asked = Instant::now();
        let started = std::thread::Builder::new()
            .name("room-ask".into())
            .spawn(move || tell.send(ask()).ok());
        if started.is_err() {
            return Heard::Waiting;
        }
        match hear.recv_timeout(limit) {
            Ok(said) => Heard::Said(said),
            Err(_) => {
                self.late = Some(Question {
                    asked,
                    hear,
                    outdated: false,
                });
                Heard::Late
            }
        }
    }

    /// Something was done that the answer to a question already asked may not know of, so that one is dropped.
    pub(super) fn outdate(&mut self) {
        if let Some(late) = &mut self.late {
            late.outdated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    const LONG: Duration = Duration::from_secs(60);
    const SHORT: Duration = Duration::from_millis(20);

    /// Asks a question that is answered with 2 after the limit.
    fn late() -> Asking<u8> {
        let mut asking = Asking::default();
        let (go, wait) = mpsc::channel::<()>();
        let slow = move || {
            wait.recv().ok();
            2
        };
        let nothing = |_| panic!("nothing was late");
        assert_eq!(asking.ask(SHORT, LONG, nothing, slow), Heard::Late);
        let still = |_| panic!("still asked");
        let again = asking.ask(LONG, LONG, still, || panic!("asked twice"));
        assert_eq!(again, Heard::Waiting);
        go.send(()).unwrap();
        asking
    }

    /// What is heard once the late answer is there: that 2, or the 3 of a new question.
    fn heard(asking: &mut Asking<u8>, good_for: Duration) -> Heard<u8> {
        let began = Instant::now();
        let mut took = None;
        let heard = loop {
            match asking.ask(LONG, good_for, |t| took = Some(t), || 3) {
                Heard::Waiting if began.elapsed() < LONG => std::thread::sleep(Duration::from_millis(1)),
                heard => break heard,
            }
        };
        assert!(took.is_some_and(|t| t >= SHORT));
        heard
    }

    #[test]
    fn a_quick_answer_is_heard_at_once() {
        let heard = Asking::default().ask(LONG, LONG, |_| panic!("nothing was late"), || 1);
        assert_eq!(heard, Heard::Said(1));
    }

    #[test]
    fn a_late_answer_is_not_waited_for_and_is_taken_once() {
        let mut asking = late();
        assert_eq!(heard(&mut asking, LONG), Heard::Said(2));
        let next = asking.ask(LONG, LONG, |_| panic!("it was taken"), || 3);
        assert_eq!(next, Heard::Said(3));
    }

    #[test]
    fn a_late_answer_that_is_too_old_is_dropped_for_a_new_one() {
        assert_eq!(heard(&mut late(), SHORT), Heard::Said(3));
    }

    #[test]
    fn a_late_answer_from_before_something_was_done_is_dropped_for_a_new_one() {
        let mut asking = late();
        asking.outdate();
        assert_eq!(heard(&mut asking, LONG), Heard::Said(3));

        let mut quick = Asking::default();
        quick.outdate();
        assert_eq!(quick.ask(LONG, LONG, |_| {}, || 1), Heard::Said(1));
    }

    #[test]
    fn an_answer_that_never_comes_does_not_stop_the_next_question() {
        let mut asking = Asking::default();
        let heard = asking.ask(
            LONG,
            LONG,
            |_| {},
            || -> u8 { std::panic::resume_unwind(Box::new(())) },
        );
        assert_eq!(heard, Heard::Late);
        assert_eq!(asking.ask(LONG, LONG, |_| {}, || 5), Heard::Said(5));
    }
}
