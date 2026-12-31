//! Loading the catalog's pictures. Each one is there as soon as it arrives, and one that fails or never answers
//! holds up no other: it is asked for once more after all the rest.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::sync::Picture;

/// How often the pictures that arrived are shown, all of them in one repaint.
pub(super) const SHOW_EVERY: Duration = Duration::from_millis(250);
/// How many pictures are downloaded at the same time, not counting the stuck ones. A slow connection shares itself
/// between these, so more of them would only make each run out of time.
const HANDS: usize = 4;
/// How many are asked for at the same time at most, the stuck ones included.
const MOST_HANDS: usize = 12;
/// A picture is stuck when the server hasn't answered after this long. One that is arriving is never stuck: on a slow
/// line others beside it would take its share, until none of them is through in time.
const NO_ANSWER: Duration = Duration::from_secs(2);
/// How long the first try may take, and the last one, which nothing waits behind.
const FIRST_TRY: Duration = Duration::from_secs(10);
const LAST_TRY: Duration = Duration::from_secs(30);

/// One try at a picture.
pub(super) struct Try<'a> {
    pub(super) token: Option<&'a str>,
    pub(super) timeout: Duration,
    /// To call when the server answers, before the picture itself is read.
    pub(super) answered: &'a dyn Fn(),
}

struct Busy {
    since: Instant,
    answered: bool,
}

struct State<T> {
    first: VecDeque<Picture>,
    /// The ones that failed once, asked for again when `first` is empty.
    again: VecDeque<Picture>,
    asked: BTreeSet<String>,
    token: Option<String>,
    /// The try each hand is on.
    busy: BTreeMap<u64, Busy>,
    hired: u64,
    arrived: Vec<(Picture, T)>,
    closed: bool,
}

/// The pictures still to load, those being loaded by a few hands (threads), and those that arrived.
pub(super) struct Pictures<T>(Mutex<State<T>>);

impl<T> Default for Pictures<T> {
    fn default() -> Self {
        Self(Mutex::new(State {
            first: VecDeque::new(),
            again: VecDeque::new(),
            asked: BTreeSet::new(),
            token: None,
            busy: BTreeMap::new(),
            hired: 0,
            arrived: Vec::new(),
            closed: false,
        }))
    }
}

impl<T> State<T> {
    fn begin(&mut self, hand: u64, since: Instant) {
        let answered = false;
        self.busy.insert(hand, Busy { since, answered });
    }

    /// How many hands are on a picture that isn't stuck.
    fn moving(&self, now: Instant) -> usize {
        self.busy
            .values()
            .filter(|b| b.answered || now.saturating_duration_since(b.since) < NO_ANSWER)
            .count()
    }
}

impl<T> Pictures<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds the pictures that weren't added before. `token` is the sign-in room icons are asked for with.
    pub(super) fn add(&self, wanted: Vec<Picture>, token: Option<String>) {
        let mut s = self.state();
        s.token = token;
        for picture in wanted {
            if s.asked.insert(picture.url().to_owned()) {
                s.first.push_back(picture);
            }
        }
    }

    /// The hands to start now, each with [`Self::work`]: a stuck picture gives its place to another.
    pub(super) fn hire(&self, now: Instant) -> Vec<u64> {
        let mut s = self.state();
        let waiting = s.first.len() + s.again.len();
        let free = HANDS
            .saturating_sub(s.moving(now))
            .min(MOST_HANDS.saturating_sub(s.busy.len()))
            .min(waiting);
        (0..free)
            .map(|_| {
                s.hired += 1;
                let hand = s.hired;
                s.begin(hand, now);
                hand
            })
            .collect()
    }

    /// A hand that couldn't be started, or that has nothing left to do.
    pub(super) fn dismiss(&self, hand: u64) {
        self.state().busy.remove(&hand);
    }

    /// Loads pictures until none is left, or until enough other hands are at it.
    pub(super) fn work(&self, hand: u64, load: impl Fn(&Picture, Try) -> Option<T>) {
        while let Some((picture, token, last)) = self.next(hand, Instant::now()) {
            let answered = || {
                if let Some(busy) = self.state().busy.get_mut(&hand) {
                    busy.answered = true;
                }
            };
            let attempt = Try {
                token: token.as_deref(),
                timeout: if last { LAST_TRY } else { FIRST_TRY },
                answered: &answered,
            };
            let image = catch_unwind(AssertUnwindSafe(|| load(&picture, attempt)));
            let mut s = self.state();
            match image.ok().flatten() {
                Some(image) => s.arrived.push((picture, image)),
                None if !last => s.again.push_back(picture),
                None => {}
            }
        }
    }

    /// The next picture for `hand`, and whether it was tried before.
    fn next(&self, hand: u64, now: Instant) -> Option<(Picture, Option<String>, bool)> {
        let mut s = self.state();
        s.busy.remove(&hand);
        if s.closed || s.moving(now) >= HANDS {
            return None;
        }
        let (picture, last) = match s.first.pop_front() {
            Some(picture) => (picture, false),
            None => (s.again.pop_front()?, true),
        };
        s.begin(hand, now);
        Some((picture, s.token.clone(), last))
    }

    /// The pictures that arrived since the last call, and whether that was all of them.
    pub(super) fn arrived(&self) -> (Vec<(Picture, T)>, bool) {
        let mut s = self.state();
        let done = s.closed || (s.first.is_empty() && s.again.is_empty() && s.busy.is_empty());
        (std::mem::take(&mut s.arrived), done)
    }

    /// Asks for nothing more. What is on its way is thrown away.
    pub(super) fn close(&self) {
        self.state().closed = true;
    }
}
