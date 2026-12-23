//! Whether the server offers a newer file of a module than the one this process loaded.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::fetch::{self, Source};
use super::{Module, Server, platform};
use crate::online::server::api::Api;

/// How long an answer stands, and how long a server that gave none is left alone.
const ANSWERED: Duration = Duration::from_secs(10 * 60);
const UNANSWERED: Duration = Duration::from_secs(60);
const CALL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Newer {
    #[default]
    Unasked,
    /// The loaded file is the newest one offered for this platform and abi, or none is offered.
    No,
    Yes,
    /// The server could not be asked.
    Unknown,
}

struct Known {
    sha256: Option<String>,
    asking: bool,
    asked: Option<Instant>,
    newer: Newer,
}

impl Known {
    fn due(&self, now: Instant) -> bool {
        let wait = match self.newer {
            Newer::Unknown => UNANSWERED,
            _ => ANSWERED,
        };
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
                sha256: None,
                asking: false,
                asked: None,
                newer: Newer::Unasked,
            }),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn loaded(&self, module: &Module) {
        self.known().sha256 = Some(module.sha256.clone());
    }

    /// The last answer.
    pub fn newer(&self) -> Newer {
        self.known().newer
    }

    /// Asks the server on its own thread, unless nothing is loaded or the last answer still stands. Returns at once.
    pub fn ask(&'static self, token: &str) {
        let sha256 = {
            let mut known = self.known();
            let Some(sha256) = known.sha256.clone() else {
                return;
            };
            if !known.due(Instant::now()) {
                return;
            }
            known.asking = true;
            sha256
        };
        let api = Api::new(token);
        let asked = std::thread::Builder::new()
            .name("module-newer".into())
            .spawn(move || self.answered(newer(&api, self.name, platform(), self.abi, &sha256)));
        if asked.is_err() {
            self.answered(Newer::Unknown);
        }
    }

    fn answered(&self, newer: Newer) {
        let mut known = self.known();
        known.asking = false;
        known.asked = Some(Instant::now());
        // A server that gives no answer takes no newer file back.
        if newer != Newer::Unknown || known.newer != Newer::Yes {
            known.newer = newer;
        }
    }
}

fn newer(api: &Api, name: &str, platform: &str, abi: u32, sha256: &str) -> Newer {
    let source = Server { name, platform, abi };
    match source.ask(api, CALL) {
        Ok(answer) => match source.pick(answer) {
            Ok(offer) if offer.sha256 != sha256 => Newer::Yes,
            _ => Newer::No,
        },
        Err(e) if fetch::unreachable(&e) => Newer::Unknown,
        Err(_) => Newer::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_folder::baseline::sha256_bytes;
    use crate::online::modules::WINDOWS;
    use crate::online::modules::tests::{listing, offer_of};
    use crate::online::server::integrity::tests::{pair, serve};

    fn said(status: &'static str, body: Vec<u8>) -> Newer {
        let (url, _, t) = serve(vec![("/v1/modules?", status, body)], 1);
        let api = Api::with_server(&url, "tok");
        let got = newer(&api, "tt-game", WINDOWS, 1, &sha256_bytes(b"loaded"));
        t.join().unwrap();
        got
    }

    #[test]
    fn only_another_file_on_offer_is_newer() {
        let key = pair();
        let offered = |bytes: &[u8]| listing(&[offer_of(&key, "1.1", 1, bytes)]);
        assert_eq!(said("200 OK", offered(b"loaded")), Newer::No);
        assert_eq!(said("200 OK", offered(b"the next build")), Newer::Yes);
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
    fn an_answer_stands_for_a_while_and_a_missing_one_for_less() {
        let now = Instant::now();
        let mut known = Known {
            sha256: None,
            asking: false,
            asked: None,
            newer: Newer::Unasked,
        };
        assert!(known.due(now));
        known.asked = Some(now);
        known.newer = Newer::No;
        assert!(!known.due(now + UNANSWERED) && known.due(now + ANSWERED));
        known.newer = Newer::Unknown;
        assert!(!known.due(now) && known.due(now + UNANSWERED));
        known.asking = true;
        assert!(!known.due(now + ANSWERED));
    }
}
