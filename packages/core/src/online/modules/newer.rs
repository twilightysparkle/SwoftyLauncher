//! Whether the server offers a newer file of a module than the one this process loaded.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::fetch::{self, Source};
use super::{Module, Server, platform};
use crate::online::server::api::Api;

/// How long an answer stands. A server that gives none is left alone for as long, and twice as long each time after, up to
/// [`LONGEST`]. Each wait gets up to [`SPREAD`] more, so the launchers don't all ask at once.
const ANSWERED: Duration = Duration::from_secs(2 * 60);
const LONGEST: Duration = Duration::from_secs(15 * 60);
const SPREAD: Duration = Duration::from_secs(30);
/// How long an answer stands for a player who opens a page or a window.
const JUST_NOW: Duration = Duration::from_secs(10);
const CALL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Newer {
    #[default]
    Unasked,
    /// Nothing newer than the loaded file is offered for this platform and abi: it is the same or an older one, or none.
    No,
    Yes,
    /// One is, but when the module was loaded it could not be had and the cached copy stood in. The next start may take
    /// that copy again.
    Missed,
    /// The server could not be asked.
    Unknown,
}

struct Known {
    version: Option<String>,
    /// The loaded file is the cached copy, in place of the server's.
    stood_in: bool,
    asking: bool,
    asked: Option<Instant>,
    /// How many times in a row the server gave no answer.
    unanswered: u32,
    spread: Duration,
    newer: Newer,
}

impl Known {
    fn wait(&self) -> Duration {
        let doubled = 1 << self.unanswered.saturating_sub(1).min(4);
        (ANSWERED * doubled).min(LONGEST) + self.spread
    }

    fn due(&self, wait: Duration, now: Instant) -> bool {
        !self.asking
            && self
                .asked
                .is_none_or(|at| now.saturating_duration_since(at) >= wait)
    }
}

/// What the server said about the module `name` this process loaded.
pub struct Watch {
    name: &'static str,
    abi: u32,
    known: Mutex<Known>,
}

impl Watch {
    pub const fn new(name: &'static str, abi: u32) -> Self {
        Self {
            name,
            abi,
            known: Mutex::new(Known {
                version: None,
                stood_in: false,
                asking: false,
                asked: None,
                unanswered: 0,
                spread: Duration::ZERO,
                newer: Newer::Unasked,
            }),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn loaded(&self, module: &Module) {
        let mut known = self.known();
        known.version = Some(module.version.clone());
        known.stood_in = module.fallback.is_some();
    }

    /// The last answer.
    pub fn newer(&self) -> Newer {
        let known = self.known();
        match known.newer {
            Newer::Yes if known.stood_in => Newer::Missed,
            newer => newer,
        }
    }

    /// Asks the server on its own thread, unless nothing is loaded or the last answer still stands. Returns at once.
    pub fn ask(&'static self, token: &str) {
        self.ask_after(None, token);
    }

    /// [`Watch::ask`] for a player who opens a page or a window: only an answer from just now still stands.
    pub fn ask_now(&'static self, token: &str) {
        self.ask_after(Some(JUST_NOW), token);
    }

    fn ask_after(&'static self, wait: Option<Duration>, token: &str) {
        let version = {
            let mut known = self.known();
            let Some(version) = known.version.clone() else {
                return;
            };
            if !known.due(wait.unwrap_or(known.wait()), Instant::now()) {
                return;
            }
            known.asking = true;
            version
        };
        let api = Api::new(token);
        let asked = std::thread::Builder::new()
            .name("module-newer".into())
            .spawn(move || self.answered(newer(&api, self.name, platform(), self.abi, &version)));
        if asked.is_err() {
            self.answered(Newer::Unknown);
        }
    }

    fn answered(&self, newer: Newer) {
        let mut known = self.known();
        known.asking = false;
        known.asked = Some(Instant::now());
        known.unanswered = match newer {
            Newer::Unknown => known.unanswered.saturating_add(1),
            _ => 0,
        };
        known.spread = SPREAD.mul_f64(RandomState::new().build_hasher().finish() as f64 / u64::MAX as f64);
        // A server that gives no answer takes no newer file back.
        if newer != Newer::Unknown || known.newer != Newer::Yes {
            known.newer = newer;
        }
    }
}

fn newer(api: &Api, name: &str, platform: &str, abi: u32, version: &str) -> Newer {
    let source = Server { name, platform, abi };
    match source.ask(api, CALL) {
        Ok(answer) => match source.pick(answer) {
            Ok(offer) if fetch::order(&offer.version) > fetch::order(version) => Newer::Yes,
            _ => Newer::No,
        },
        Err(e) if fetch::unreachable(&e) => Newer::Unknown,
        Err(_) => Newer::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::modules::WINDOWS;
    use crate::online::modules::tests::{listing, offer_of};
    use crate::online::server::integrity::tests::{pair, serve};

    fn said(status: &'static str, body: Vec<u8>) -> Newer {
        let (url, _, t) = serve(vec![("/v1/modules?", status, body)], 1);
        let api = Api::with_server(&url, "tok");
        let got = newer(&api, "tt-game", WINDOWS, 1, "1.9");
        t.join().unwrap();
        got
    }

    #[test]
    fn only_a_later_version_on_offer_is_newer() {
        let key = pair();
        let offered = |version: &str| listing(&[offer_of(&key, version, 1, b"a build")]);
        assert_eq!(said("200 OK", offered("1.9")), Newer::No);
        assert_eq!(said("200 OK", offered("1.10")), Newer::Yes);
        assert_eq!(
            said("200 OK", offered("1.8")),
            Newer::No,
            "the server went back a version"
        );
        assert_eq!(said("200 OK", listing(&[])), Newer::No);
        assert_eq!(said("403 Forbidden", b"{}".to_vec()), Newer::No);
        assert_eq!(said("503 Service Unavailable", b"{}".to_vec()), Newer::Unknown);
    }

    #[test]
    fn a_server_without_an_answer_takes_no_newer_file_back() {
        let watch = Watch::new("tt-game", 1);
        watch.answered(Newer::Unknown);
        assert_eq!(watch.newer(), Newer::Unknown);
        for newer in [Newer::Yes, Newer::Unknown] {
            watch.answered(newer);
            assert_eq!(watch.newer(), Newer::Yes);
        }
        watch.answered(Newer::No);
        assert_eq!(watch.newer(), Newer::No);
    }

    #[test]
    fn a_newer_module_that_could_not_be_had_at_the_start_is_not_promised_for_the_next_one() {
        let watch = Watch::new("tt-game", 1);
        let mut module = Module {
            name: "tt-game".into(),
            version: "1.9".into(),
            path: "tt-game.dll".into(),
            sha256: String::new(),
            fallback: Some("its download broke off a short while ago".into()),
        };
        watch.loaded(&module);
        watch.answered(Newer::Yes);
        assert_eq!(watch.newer(), Newer::Missed);
        watch.answered(Newer::Unknown);
        assert_eq!(watch.newer(), Newer::Missed, "it is still on offer");
        watch.answered(Newer::No);
        assert_eq!(watch.newer(), Newer::No);
        module.fallback = None;
        watch.loaded(&module);
        watch.answered(Newer::Yes);
        assert_eq!(watch.newer(), Newer::Yes);
    }

    #[test]
    fn an_answer_stands_for_a_while_and_a_silent_server_is_asked_less_and_less() {
        let now = Instant::now();
        let mut known = Known {
            version: None,
            stood_in: false,
            asking: false,
            asked: None,
            unanswered: 0,
            spread: Duration::ZERO,
            newer: Newer::Unasked,
        };
        assert!(known.due(known.wait(), now));
        known.asked = Some(now);
        assert!(!known.due(known.wait(), now + JUST_NOW) && known.due(known.wait(), now + ANSWERED));
        assert!(known.due(JUST_NOW, now + JUST_NOW), "a window was opened");
        let mut minutes = Vec::new();
        for unanswered in [1, 2, 3, 4, 5, u32::MAX] {
            known.unanswered = unanswered;
            minutes.push(known.wait().as_secs() / 60);
        }
        assert_eq!(minutes, [2, 4, 8, 15, 15, 15]);
        known.spread = SPREAD;
        assert_eq!(known.wait(), LONGEST + SPREAD);
        known.asking = true;
        assert!(!known.due(JUST_NOW, now + LONGEST));
    }

    #[test]
    fn an_answer_ends_the_longer_waits_and_every_wait_is_spread() {
        let watch = Watch::new("tt-game", 1);
        watch.answered(Newer::Unknown);
        watch.answered(Newer::Unknown);
        assert!(watch.known().wait() >= ANSWERED * 2);
        let mut waits = std::collections::BTreeSet::new();
        for _ in 0..20 {
            watch.answered(Newer::No);
            waits.insert(watch.known().wait());
        }
        assert!(waits.len() > 1);
        assert!(waits.iter().all(|w| (ANSWERED..=ANSWERED + SPREAD).contains(w)));
    }
}
