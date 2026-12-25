//! The one way the launcher gets a signed file the server publishes, for the server modules and the integrity
//! module alike. Each kind says how its offer is asked for, picked and signed through [`Source`]; the steps
//! are the same for all of them:
//!
//! 1. ask for the offer, and again after a short wait while the server can't be reached or is busy ([`Retry`]);
//!    with a cached copy to fall back on only where [`Retry::with_copy`] says so, and never while this machine
//!    is offline;
//! 2. check the offer's fields and both its signatures, Ed25519 and ML-DSA-65, against the pinned [`Keys`];
//! 3. use the cached copy when it has the offered size and sha256;
//! 4. else download it from the offer's `cdn_url`, when it has one the launcher follows and the bytes there
//!    verify, else from the server, going on from what an earlier start already has of the same file;
//! 5. when the server can't be reached for the offer or the download, the newest cached copy whose stored
//!    offer and bytes still verify; a download that broke off is then not started again for [`PAUSE`].
//!
//! The offer is kept as `offer.json` beside each cached copy so step 5 can verify it again offline.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aws_lc_rs::signature::{ED25519, ML_DSA_65, UnparsedPublicKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::Unavailable;
use super::transfer::{Download, Limits};
use crate::game_folder::baseline::sha256_bytes;
use crate::online::server::api::{Api, ApiError};
use crate::online::server::integrity::{ML_DSA_PUBLIC_KEY, PUBLIC_KEY, decode, valid_version};

pub(crate) const OFFER_FILE: &str = "offer.json";
const KEEP: usize = 2;
/// Beside the cached versions: the sha256 of the file whose download broke off, written when it did.
const BROKE_OFF: &str = ".broke-off";
/// Beside the cached versions: the folder with what has arrived of the wanted file, until the whole file is there.
const PARTIAL: &str = ".partial";
/// How long the cached copy is used at once after the download of that file broke off.
const PAUSE: Duration = Duration::from_secs(15 * 60);
/// The usual timeout of an offer request.
const CALL: Duration = Duration::from_secs(4);

/// The public keys every signed server file is checked against. The server signs each file with both, and an
/// offer is taken only when both signatures verify: a break of Ed25519, by a quantum computer or a weakness in
/// elliptic curves, does not forge ML-DSA-65, and a flaw in ML-DSA-65 does not forge Ed25519.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keys {
    pub ed25519: Vec<u8>,
    pub ml_dsa: Vec<u8>,
}

impl Keys {
    /// The keys pinned in this launcher.
    pub(crate) fn pinned() -> Result<Self, Unavailable> {
        Ok(Self {
            ed25519: decode(PUBLIC_KEY).ok_or("the pinned Ed25519 key is not valid base64")?,
            ml_dsa: decode(ML_DSA_PUBLIC_KEY.trim()).ok_or("the pinned ML-DSA key is not valid base64")?,
        })
    }
}

/// The fields of an offer the fetch itself needs.
pub(crate) trait Signed: Serialize + DeserializeOwned + Clone {
    fn version(&self) -> &str;
    fn sha256(&self) -> &str;
    fn size(&self) -> u64;
    /// The name the file is kept under in its version's folder.
    fn file(&self) -> &str;
    fn cdn_url(&self) -> Option<&str>;
}

/// One kind of signed file.
pub(crate) trait Source {
    type Offer: Signed;
    /// The folder that holds one folder per cached version.
    fn base(&self, data: &Path) -> PathBuf;
    /// The server's answer about what it offers.
    fn ask(&self, api: &Api, timeout: Duration) -> Result<Value, ApiError>;
    /// The offer in that answer, or why there is none.
    fn pick(&self, answer: Value) -> Result<Self::Offer, Unavailable>;
    /// Why the server's refusal to answer means there is no file, for an error that is not [`unreachable`].
    fn refused(&self, e: ApiError) -> Unavailable {
        Unavailable::answered(e)
    }
    /// Everything about an offer that can be judged without the file, the signature included. It is also
    /// what a stored offer must pass for its cached copy to be used offline.
    fn check(&self, keys: &Keys, offer: &Self::Offer) -> Result<(), Unavailable>;
    /// The path of the file on the server.
    fn file(&self, offer: &Self::Offer) -> String;
    /// How long after the server last offered a version its cached copy may still stand in for the server's.
    fn max_age(&self) -> Option<Duration> {
        None
    }
}

/// A verified file: its version, where it is kept and its sha256, and when the server's copy could not be had,
/// why (the file is then the newest cached copy that still verifies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
    pub fallback: Option<String>,
    pub origin: Origin,
}

/// Where the bytes of a [`Fetched`] file came from this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Server,
    Cdn,
    Cache,
}

/// How the offer is asked for again: one more try after each `backoff` wait, while the time
/// since the first try leaves room for the wait and `min_try` within `budget`. A later try gets what is left of
/// the budget as its timeout, at most the call's usual one. A download takes only the waits from here; its limits are
/// [`Limits`]'.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    pub backoff: Vec<Duration>,
    pub budget: Duration,
    pub min_try: Duration,
    /// Try again also when a cached copy could stand in for the server's: for a file whose old version does not
    /// work with the other players' new one.
    pub with_copy: bool,
    /// Don't try again while this machine is offline ([`ApiError::offline`]).
    pub(crate) online_only: bool,
    /// The timeout of the first offer request, and the most a later one gets. The source's own call may cap both.
    pub(crate) first_ask: Duration,
    pub(crate) later_ask: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            backoff: vec![Duration::from_secs(1), Duration::from_secs(2)],
            budget: Duration::from_secs(12),
            min_try: Duration::from_secs(2),
            with_copy: false,
            online_only: false,
            first_ask: CALL,
            later_ask: CALL,
        }
    }
}

impl Retry {
    /// One try only.
    pub fn none() -> Self {
        Self {
            backoff: Vec::new(),
            budget: Duration::ZERO,
            min_try: Duration::ZERO,
            with_copy: false,
            online_only: false,
            first_ask: CALL,
            later_ask: CALL,
        }
    }

    /// The usual tries, up to 15 seconds together and also with a cached copy at hand. A server that is slow gets
    /// two, the second with more time.
    pub fn patient() -> Self {
        Self {
            budget: Duration::from_secs(15),
            with_copy: true,
            first_ask: Duration::from_secs(5),
            later_ask: Duration::from_secs(9),
            ..Self::default()
        }
    }
}

/// Whether the server gave no answer, as opposed to refusing: not reached, timed out, rate limited or busy.
pub(crate) fn unreachable(e: &ApiError) -> bool {
    matches!(e.status, 0 | 408 | 429) || e.status >= 500
}

pub(crate) fn retryable(e: &ApiError) -> bool {
    matches!(e.status, 0 | 408) || e.status >= 500
}

/// `call` with the `usual` timeout, then again as `retry` allows while it fails with a [`retryable`] error.
fn with_retry<T>(
    what: &str,
    retry: &Retry,
    started: Instant,
    usual: Duration,
    out: &dyn Fn(&str),
    mut call: impl FnMut(Duration) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let tries = retry.backoff.len() + 1;
    let mut timeout = usual;
    for n in 0.. {
        let e = match call(timeout) {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        let Some(wait) = retry
            .backoff
            .get(n)
            .copied()
            .filter(|_| retryable(&e) && !(retry.online_only && e.offline))
        else {
            return Err(e);
        };
        let left = retry.budget.saturating_sub(started.elapsed());
        if left < wait + retry.min_try {
            return Err(e);
        }
        out(&format!(
            "{what} failed ({}); trying again in {} s (try {} of {tries})",
            e.message,
            wait.as_millis() as f64 / 1000.0,
            n + 2
        ));
        std::thread::sleep(wait);
        timeout = usual.min(left - wait);
    }
    unreachable!("the loop returns")
}

/// The verified file `source` offers, by the steps in the module documentation. `what` names it in the lines
/// `out` gets for each try again.
pub(crate) fn ensure<S: Source>(
    data: &Path,
    api: &Api,
    source: &S,
    keys: &Keys,
    retry: &Retry,
    what: &str,
    out: &dyn Fn(&str),
) -> Result<Fetched, Unavailable> {
    let started = Instant::now();
    let base = source.base(data);
    let kept = cached(source, &base, keys);
    let retry = &match kept {
        None => retry.clone(),
        Some(_) if retry.with_copy => Retry {
            online_only: true,
            ..retry.clone()
        },
        Some(_) => Retry::none(),
    };
    let offline = |e: ApiError| match kept.clone() {
        Some(mut found) => {
            found.fallback = Some(e.message);
            Ok(found)
        }
        None => Err(Unavailable::unreachable(e.message)),
    };
    let mut first = true;
    let answer = match with_retry(
        &format!("{what}: asking for the offer"),
        retry,
        started,
        retry.later_ask,
        out,
        |t| {
            let t = if std::mem::take(&mut first) {
                t.min(retry.first_ask)
            } else {
                t
            };
            source.ask(api, t)
        },
    ) {
        Ok(v) => v,
        Err(e) if unreachable(&e) => return offline(e),
        Err(e) => return Err(source.refused(e)),
    };
    let offer = source.pick(answer)?;
    source.check(keys, &offer)?;
    let folder = base.join(offer.version());
    let path = folder.join(offer.file());
    let mut origin = Origin::Cache;
    if !matches(&path, &offer) {
        if kept.is_some() && paused(&base, offer.sha256()) {
            return offline(ApiError::network(
                "its download broke off a short while ago".to_owned(),
            ));
        }
        origin = Origin::Cdn;
        let limits = match &kept {
            Some(_) => Limits::spare(),
            None => Limits::needed(),
        };
        let mut download = Download::new(what, offer.size(), offer.sha256(), limits, out)
            .keeping(&base.join(PARTIAL), offer.version());
        let bytes = match from_cdn(&offer, &mut download) {
            Some(bytes) => bytes,
            None => match download.tried(retry, || api.file(&source.file(&offer))) {
                Ok(bytes) => {
                    origin = Origin::Server;
                    bytes
                }
                Err(e) if unreachable(&e) => {
                    if kept.is_some() && e.status == 0 {
                        std::fs::write(base.join(BROKE_OFF), offer.sha256()).ok();
                    }
                    return offline(e).map_err(|e| Unavailable { broke_off: true, ..e });
                }
                Err(e) => return Err(Unavailable::answered(e)),
            },
        };
        std::fs::remove_dir_all(base.join(PARTIAL)).ok();
        if bytes.len() as u64 != offer.size() {
            return Err(format!(
                "the download is {} bytes, the offer says {}",
                bytes.len(),
                offer.size()
            )
            .into());
        }
        if sha256_bytes(&bytes) != offer.sha256() {
            return Err("the download does not have the offered sha256".into());
        }
        store(&folder, offer.file(), &bytes).map_err(|e| format!("storing the file: {e}"))?;
    } else {
        std::fs::remove_dir_all(base.join(PARTIAL)).ok();
    }
    let noted = serde_json::to_vec_pretty(&offer)
        .map_err(std::io::Error::other)
        .and_then(|doc| store(&folder, OFFER_FILE, &doc));
    if let Err(e) = noted {
        return Err(format!("storing the file: {e}").into());
    }
    prune(&base, offer.version());
    Ok(Fetched {
        version: offer.version().to_owned(),
        path,
        sha256: offer.sha256().to_owned(),
        fallback: None,
        origin,
    })
}

/// Whether the download of the file `sha256` broke off less than [`PAUSE`] ago.
fn paused(base: &Path, sha256: &str) -> bool {
    let note = base.join(BROKE_OFF);
    std::fs::read_to_string(&note).is_ok_and(|s| s == sha256)
        && std::fs::metadata(&note)
            .and_then(|m| m.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < PAUSE))
}

/// The newest cached version under `base` whose stored offer passes `source`'s checks, was offered within
/// `source`'s [`Source::max_age`], and whose file has the offered size and sha256. The stored offer is written
/// again each time the server offers that version, so its modified time is when it was last offered.
pub(crate) fn cached<S: Source>(source: &S, base: &Path, keys: &Keys) -> Option<Fetched> {
    let fresh = |kept: &Path| {
        source.max_age().is_none_or(|max| {
            std::fs::metadata(kept)
                .and_then(|m| m.modified())
                .is_ok_and(|at| at.elapsed().map_or(true, |age| age <= max))
        })
    };
    let mut found: Vec<(Vec<u64>, Fetched)> = std::fs::read_dir(base)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let folder = entry.path();
            let kept = folder.join(OFFER_FILE);
            let offer: S::Offer = serde_json::from_slice(&std::fs::read(&kept).ok()?).ok()?;
            if entry.file_name().to_str() != Some(offer.version())
                || source.check(keys, &offer).is_err()
                || !fresh(&kept)
            {
                return None;
            }
            let path = folder.join(offer.file());
            matches(&path, &offer).then(|| {
                (
                    order(offer.version()),
                    Fetched {
                        version: offer.version().to_owned(),
                        path,
                        sha256: offer.sha256().to_owned(),
                        fallback: None,
                        origin: Origin::Cache,
                    },
                )
            })
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.version.cmp(&b.1.version)));
    found.pop().map(|(_, m)| m)
}

/// Whether `signature` and `ml_dsa_signature` (base64) over `message` are the Ed25519 and ML-DSA-65 signatures
/// of `keys`.
pub(crate) fn signed_by(
    keys: &Keys,
    message: &[u8],
    signature: &str,
    ml_dsa_signature: &str,
) -> Result<(), Unavailable> {
    if ml_dsa_signature.is_empty() {
        return Err("the offer has no ML-DSA signature".into());
    }
    let signature = decode(signature).ok_or("the Ed25519 signature is not valid base64")?;
    let ml_dsa_signature = decode(ml_dsa_signature).ok_or("the ML-DSA signature is not valid base64")?;
    UnparsedPublicKey::new(&ED25519, &keys.ed25519)
        .verify(message, &signature)
        .map_err(|_| "the Ed25519 signature does not match the pinned key")?;
    UnparsedPublicKey::new(&ML_DSA_65, &keys.ml_dsa)
        .verify(message, &ml_dsa_signature)
        .map_err(|_| "the ML-DSA signature does not match the pinned key".into())
}

/// The checks every offer's own fields get: a plain version, a lowercase sha256 and a size within `max`.
pub(crate) fn plain(version: &str, sha256: &str, size: u64, max: u64) -> Result<(), Unavailable> {
    if !valid_version(version) {
        return Err("the offered version is not a plain version string".into());
    }
    if sha256.len() != 64 || !sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err("the offered hash is not a lowercase sha256".into());
    }
    if size == 0 || size > max {
        return Err(format!("the offered size of {size} bytes is out of range").into());
    }
    Ok(())
}

/// The offered file from its `cdn_url`, when the offer has one the launcher follows and the bytes there have
/// the offered size and sha256. No sign-in is sent. `None` sends the launcher to the server instead.
fn from_cdn<O: Signed>(offer: &O, download: &mut Download<'_>) -> Option<Vec<u8>> {
    let url = offer.cdn_url().filter(|url| cdn_link(url))?;
    let bytes = download.elsewhere(ureq::get(url)).ok()?;
    (bytes.len() as u64 == offer.size() && sha256_bytes(&bytes) == offer.sha256()).then_some(bytes)
}

/// A CDN link the launcher follows: https, or plain http on this machine.
pub(crate) fn cdn_link(url: &str) -> bool {
    url.starts_with("https://")
        || (url.starts_with("http://") && crate::online::server::http::bearer_allowed(url))
}

/// A dotted version as numbers, so `1.10` sorts after `1.9`.
pub(super) fn order(version: &str) -> Vec<u64> {
    version.split('.').map(|part| part.parse().unwrap_or(0)).collect()
}

fn matches<O: Signed>(path: &Path, offer: &O) -> bool {
    std::fs::read(path).is_ok_and(|b| b.len() as u64 == offer.size() && sha256_bytes(&b) == offer.sha256())
}

fn store(folder: &Path, file: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let tmp = folder.join(format!("{file}.{}.tmp", std::process::id()));
    let done = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, folder.join(file)));
    if done.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    done
}

/// Keep `current` and the newest other version; the rest go.
fn prune(base: &Path, current: &str) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let mut others: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| valid_version(n) && n != current)
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    others.sort_by_key(|o| std::cmp::Reverse(o.0));
    for (_, path) in others.into_iter().skip(KEEP - 1) {
        std::fs::remove_dir_all(path).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api_error(status: u16) -> ApiError {
        ApiError {
            status,
            message: format!("HTTP {status}"),
            retry_after: None,
            offline: false,
        }
    }

    fn quick() -> Retry {
        Retry {
            backoff: vec![Duration::from_millis(10), Duration::from_millis(10)],
            budget: Duration::from_secs(5),
            min_try: Duration::from_millis(1),
            ..Retry::none()
        }
    }

    #[test]
    fn a_failed_call_is_tried_again_with_a_line_each_and_a_refusal_is_not() {
        let lines = std::cell::RefCell::new(Vec::new());
        let mut calls = 0;
        let got = with_retry(
            "asking",
            &quick(),
            Instant::now(),
            CALL,
            &|l| lines.borrow_mut().push(l.to_owned()),
            |_| {
                calls += 1;
                if calls < 3 {
                    Err(api_error(if calls == 1 { 0 } else { 503 }))
                } else {
                    Ok(7)
                }
            },
        );
        assert_eq!((got.unwrap(), calls), (7, 3));
        let lines = lines.into_inner();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("asking failed (HTTP 0); trying again in 0.01 s (try 2 of 3)"),
            "{lines:?}"
        );

        let mut calls = 0;
        let got: Result<(), _> = with_retry("asking", &quick(), Instant::now(), CALL, &|_| {}, |_| {
            calls += 1;
            Err(api_error(404))
        });
        assert_eq!((got.unwrap_err().status, calls), (404, 1));

        let mut calls = 0;
        let got: Result<(), _> = with_retry("asking", &quick(), Instant::now(), CALL, &|_| {}, |_| {
            calls += 1;
            Err(api_error(429))
        });
        assert_eq!((got.unwrap_err().status, calls), (429, 1));
    }

    #[test]
    fn tries_end_with_the_last_wait_or_the_budget() {
        let mut calls = 0;
        let got: Result<(), _> = with_retry("asking", &quick(), Instant::now(), CALL, &|_| {}, |_| {
            calls += 1;
            Err(api_error(0))
        });
        assert!(got.is_err());
        assert_eq!(calls, 3);

        let tight = Retry {
            budget: Duration::from_millis(5),
            ..quick()
        };
        let mut calls = 0;
        let _: Result<(), _> = with_retry("asking", &tight, Instant::now(), CALL, &|_| {}, |_| {
            calls += 1;
            Err(api_error(0))
        });
        assert_eq!(calls, 1);

        let mut timeouts = Vec::new();
        let _: Result<(), _> = with_retry("asking", &quick(), Instant::now(), CALL, &|_| {}, |t| {
            timeouts.push(t);
            Err(api_error(0))
        });
        assert_eq!(timeouts[0], CALL);
        assert!(timeouts[1..].iter().all(|t| *t <= CALL));
    }

    #[test]
    fn an_offline_machine_is_not_asked_again_when_a_copy_stands_in() {
        let down = || ApiError {
            offline: true,
            ..api_error(0)
        };
        for (online_only, tries) in [(true, 1), (false, 3)] {
            let retry = Retry {
                online_only,
                ..quick()
            };
            let mut calls = 0;
            let _: Result<(), _> = with_retry("asking", &retry, Instant::now(), CALL, &|_| {}, |_| {
                calls += 1;
                Err(down())
            });
            assert_eq!(calls, tries);
        }
    }

    #[test]
    fn a_later_offer_request_has_longer_than_the_first_and_both_fit_the_budget() {
        let r = Retry::patient();
        assert!(r.later_ask > r.first_ask);
        assert!(r.first_ask + r.backoff[0] + r.later_ask <= r.budget);
        assert!(r.budget <= Duration::from_secs(15));
        assert!(r.with_copy && !Retry::default().with_copy);
    }

    #[test]
    fn the_default_tries_stay_within_the_budget() {
        let r = Retry::default();
        assert_eq!(r.backoff.len(), 2);
        assert!(r.budget <= Duration::from_secs(12));
        assert!(Retry::none().backoff.is_empty());
    }
}
