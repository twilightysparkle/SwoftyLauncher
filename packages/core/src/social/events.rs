//! The social events long poll: one background thread per signed-in session asks `/v1/social/events` again and
//! again, backs off when the server can't be reached, and hands what happened to the launcher as [`Update`]s.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::Event;
use super::Events;
use super::client::Client;
use crate::online::server::api::ApiError;
use crate::online::server::pool::spread;

const BACKOFF_FIRST: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
const SLEEP_STEP: Duration = Duration::from_millis(250);

/// What the poll tells the launcher.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Things that happened, in order.
    Events(Vec<Event>),
    /// The server lost track of the cursor: refetch everything.
    Reset,
    /// The server can't be reached right now; the poll keeps trying.
    Offline,
    /// The server has no social API. The poll stopped.
    Unavailable,
    /// The session is signed out or banned. The poll stopped.
    SignedOut,
}

/// The waits between failed polls: 1 s, doubling to 30 s, or what the server asks for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    next: Option<Duration>,
}

impl Backoff {
    pub fn next(&mut self, asked: Option<u64>) -> Duration {
        let wait = self.next.unwrap_or(BACKOFF_FIRST);
        self.next = Some((wait * 2).min(BACKOFF_MAX));
        asked
            .map(Duration::from_secs)
            .map_or(wait, |a| a.max(wait))
            .min(BACKOFF_MAX)
    }

    pub fn reset(&mut self) {
        self.next = None;
    }
}

/// Runs the poll until `sink` refuses an update, `wait` says to stop, or the server says the session or the
/// social API is gone. `fetch` asks for the events after a cursor; `wait` sleeps and answers false once the poll
/// should stop.
pub fn run(
    mut fetch: impl FnMut(u64) -> Result<Events, ApiError>,
    mut wait: impl FnMut(Duration) -> bool,
    mut sink: impl FnMut(Update) -> bool,
) {
    let mut cursor = 0;
    let mut backoff = Backoff::default();
    let mut offline = false;
    loop {
        match fetch(cursor) {
            Ok(page) => {
                backoff.reset();
                offline = false;
                cursor = page.cursor;
                let update = match (page.reset, page.events.is_empty()) {
                    (true, _) => Some(Update::Reset),
                    (false, false) => Some(Update::Events(page.events)),
                    (false, true) => None,
                };
                if update.is_some_and(|u| !sink(u)) {
                    return;
                }
                if !wait(Duration::ZERO) {
                    return;
                }
            }
            Err(e) if e.status == 404 => {
                sink(Update::Unavailable);
                return;
            }
            Err(e) if matches!(e.status, 401 | 403) => {
                sink(Update::SignedOut);
                return;
            }
            Err(e) => {
                if !offline && !sink(Update::Offline) {
                    return;
                }
                offline = true;
                if !wait(backoff.next(e.retry_after)) {
                    return;
                }
            }
        }
    }
}

/// The poll's thread for one session. Dropping it stops the thread once its open request ends.
#[derive(Debug)]
pub struct Poll {
    stop: Arc<AtomicBool>,
}

impl Poll {
    /// Starts polling with the session `token`, handing each update to `sink` on the poll's thread; the poll
    /// stops when `sink` answers false.
    pub fn start(token: &str, sink: impl FnMut(Update) -> bool + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let client = Client::new(token);
        let stopped = stop.clone();
        let spawned = std::thread::Builder::new()
            .name("social-events".into())
            .spawn(move || {
                let asleep = stopped.clone();
                run(
                    |cursor| client.events(cursor),
                    move |d| sleep(spread(d), &asleep),
                    sink,
                );
            });
        if let Err(e) = spawned {
            eprintln!("swofty-launcher: couldn't start the social events thread: {e}");
        }
        Self { stop }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Poll {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sleep(d: Duration, stop: &AtomicBool) -> bool {
    let mut left = d;
    while !left.is_zero() && !stop.load(Ordering::Relaxed) {
        let step = left.min(SLEEP_STEP);
        std::thread::sleep(step);
        left -= step;
    }
    !stop.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, retry_after: Option<u64>) -> ApiError {
        ApiError {
            status,
            message: "no".into(),
            retry_after,
            offline: false,
        }
    }

    #[test]
    fn backoff_doubles_to_thirty_seconds_and_honours_retry_after() {
        let mut b = Backoff::default();
        let waits: Vec<u64> = (0..7).map(|_| b.next(None).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        b.reset();
        assert_eq!(b.next(Some(5)).as_secs(), 5);
        assert_eq!(b.next(Some(500)).as_secs(), 30);
    }

    #[test]
    fn the_poll_follows_the_cursor_reports_resets_and_backs_off_while_offline() {
        let mut answers = vec![
            Ok(Events {
                cursor: 4,
                reset: true,
                ..Default::default()
            }),
            Ok(Events {
                cursor: 4,
                ..Default::default()
            }),
            Ok(Events {
                cursor: 6,
                events: vec![Event::Friends],
                ..Default::default()
            }),
            Err(refused(0, None)),
            Err(refused(503, None)),
            Ok(Events {
                cursor: 7,
                events: vec![Event::Friends],
                ..Default::default()
            }),
            Err(refused(401, None)),
        ]
        .into_iter();
        let mut cursors = Vec::new();
        let mut waits = Vec::new();
        let mut updates = Vec::new();
        run(
            |c| {
                cursors.push(c);
                answers.next().unwrap()
            },
            |d| {
                waits.push(d.as_secs());
                true
            },
            |u| {
                updates.push(u);
                true
            },
        );
        assert_eq!(cursors, [0, 4, 4, 6, 6, 6, 7]);
        assert_eq!(waits, [0, 0, 0, 1, 2, 0]);
        assert_eq!(
            updates,
            [
                Update::Reset,
                Update::Events(vec![Event::Friends]),
                Update::Offline,
                Update::Events(vec![Event::Friends]),
                Update::SignedOut,
            ]
        );
    }

    #[test]
    fn the_poll_stops_for_a_server_without_social_or_when_told_to() {
        let mut updates = Vec::new();
        run(
            |_| Err(refused(404, None)),
            |_| true,
            |u| {
                updates.push(u);
                true
            },
        );
        assert_eq!(updates, [Update::Unavailable]);
        let mut asked = 0;
        run(
            |_| {
                asked += 1;
                Err(refused(0, None))
            },
            |_| false,
            |_| true,
        );
        assert_eq!(asked, 1);
    }
}
