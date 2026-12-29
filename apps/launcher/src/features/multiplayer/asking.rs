//! Asks something of another thread each second without letting the window wait long for it: the F1 Manager 2024 room
//! module answers at once as a rule, but not while it waits for the server itself.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(super) struct Asking<T> {
    /// The question that took too long, and when it was asked.
    late: Option<(Instant, Receiver<T>)>,
}

impl<T> Default for Asking<T> {
    fn default() -> Self {
        Self { late: None }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Heard<T> {
    Now(T),
    /// No answer within the limit, for the first time since the last one.
    Late,
    /// Still none; nothing was asked again.
    Waiting,
}

impl<T: Send + 'static> Asking<T> {
    /// What `ask` says, if it does within `limit`. A question that took longer is let finish before the next, and its
    /// answer is dropped: what it tells of may have changed since. `after` hears how long it took.
    pub(super) fn ask(
        &mut self,
        limit: Duration,
        after: impl FnOnce(Duration),
        ask: impl FnOnce() -> T + Send + 'static,
    ) -> Heard<T> {
        if let Some((asked, late)) = &self.late {
            if matches!(late.try_recv(), Err(TryRecvError::Empty)) {
                return Heard::Waiting;
            }
            after(asked.elapsed());
            self.late = None;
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
            Ok(said) => Heard::Now(said),
            Err(_) => {
                self.late = Some((asked, hear));
                Heard::Late
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    const LONG: Duration = Duration::from_secs(60);
    const SHORT: Duration = Duration::from_millis(20);

    #[test]
    fn a_late_answer_is_not_waited_for_and_is_dropped_for_a_new_one() {
        let mut asking = Asking::default();
        assert_eq!(
            asking.ask(LONG, |_| panic!("nothing was late"), || 1),
            Heard::Now(1)
        );

        let (go, wait) = mpsc::channel::<()>();
        let slow = move || {
            wait.recv().ok();
            2
        };
        assert_eq!(
            asking.ask(SHORT, |_| panic!("nothing was late"), slow),
            Heard::Late
        );
        let again = asking.ask(LONG, |_| panic!("still asked"), || panic!("asked twice"));
        assert_eq!(again, Heard::Waiting);

        go.send(()).unwrap();
        let began = Instant::now();
        let mut took = None;
        let now = loop {
            match asking.ask(LONG, |t| took = Some(t), || 3) {
                Heard::Waiting if began.elapsed() < LONG => std::thread::sleep(Duration::from_millis(1)),
                heard => break heard,
            }
        };
        assert_eq!(now, Heard::Now(3), "the late 2 is old by now");
        assert!(took.is_some_and(|t| t >= SHORT));
    }

    #[test]
    fn an_answer_that_never_comes_does_not_stop_the_next_question() {
        let mut asking = Asking::default();
        let heard = asking.ask(LONG, |_| {}, || -> u8 { std::panic::resume_unwind(Box::new(())) });
        assert_eq!(heard, Heard::Late);
        assert_eq!(asking.ask(LONG, |_| {}, || 5), Heard::Now(5));
    }
}
