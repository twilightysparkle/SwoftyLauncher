//! Gets the bytes of one signed file over a line of any speed. There is no limit on how long a file may take while
//! data arrives, short of [`Limits::total`]; a transfer that stands still for [`Limits::idle`] or breaks is tried
//! again, from where it stopped when the server can do that, also by a later start of the launcher ([`Partial`]).
//! What arrived is only bytes: [`super::fetch`] checks the size, the hash and the signatures.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ureq::RequestBuilder;
use ureq::typestate::WithoutBody;

use super::fetch::{Retry, retryable};
use crate::game_folder::baseline::sha256_bytes;
use crate::online::server::api::{ApiError, no_way};

/// The most requests of one download that may bring nothing new. The ones that do are not counted, so a line that
/// drops every connection after a while still gets the file, within [`Limits::total`].
const TRIES: usize = 8;
/// How many new bytes are kept in memory only while they arrive.
const KEEP_EVERY: usize = 256 * 1024;
const SAY_EVERY: Duration = Duration::from_secs(5);
const REFUSAL_MAX: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Limits {
    pub connect: Duration,
    /// How long nothing may arrive.
    pub idle: Duration,
    /// All tries together, the waits between them included.
    pub total: Duration,
    /// The waits before the file is asked for again from its start, because the server cannot send the rest: one per
    /// time that is done, each up to twice as long as said here so that not everybody comes back at once.
    pub restarts: [Duration; 2],
}

impl Limits {
    /// For a file nothing can stand in for: 6.8 MB arrive within this at 0.1 Mbit/s.
    pub(crate) const fn needed() -> Self {
        Self {
            connect: Duration::from_secs(10),
            idle: Duration::from_secs(20),
            total: Duration::from_secs(10 * 60),
            restarts: [Duration::from_secs(5), Duration::from_secs(20)],
        }
    }

    /// For a file a cached copy can stand in for, also an older one: enough for 6.8 MB at 0.5 Mbit/s.
    pub(crate) const fn spare() -> Self {
        Self {
            total: Duration::from_secs(2 * 60),
            ..Self::needed()
        }
    }
}

/// How much of a file has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub size: u64,
}

impl Progress {
    /// Both in megabytes, with one decimal.
    pub fn megabytes(self) -> (String, String) {
        let mb = |n: u64| format!("{:.1}", n as f64 / 1e6);
        (mb(self.done), mb(self.size))
    }
}

impl std::fmt::Display for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (done, size) = self.megabytes();
        write!(f, "{done} of {size} MB")
    }
}

static RUNNING: Mutex<BTreeMap<String, Progress>> = Mutex::new(BTreeMap::new());

fn running() -> MutexGuard<'static, BTreeMap<String, Progress>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// How far the download of `what` is that this process runs now.
pub(crate) fn progress(what: &str) -> Option<Progress> {
    running().get(what).copied()
}

/// What has arrived of one file, on disk for the next start. It is only ever the beginning of the file whose hash is in
/// its name, and only where to go on from: the whole file is checked like one that came in a single piece.
struct Partial {
    path: PathBuf,
    saved: usize,
}

impl Partial {
    /// The partial file of `version` with `sha256` in `folder`, with its bytes; the ones of other files are removed.
    fn open(folder: &Path, version: &str, sha256: &str, size: u64) -> (Self, Vec<u8>) {
        let name = format!("{version}-{sha256}");
        for other in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if other.file_name().to_str() != Some(&name) {
                std::fs::remove_file(other.path()).ok();
            }
        }
        let path = folder.join(name);
        let part = std::fs::metadata(&path).is_ok_and(|m| (1..size).contains(&m.len()));
        let have = part.then(|| std::fs::read(&path).ok()).flatten();
        let mut new = Self { path, saved: 0 };
        match have {
            Some(have) => {
                new.saved = have.len();
                (new, have)
            }
            None => {
                new.discard();
                (new, Vec::new())
            }
        }
    }

    /// Writes what `have` has more than the file. A file that can't be written is given up.
    fn save(&mut self, have: &[u8]) {
        if have.len() < self.saved {
            self.discard();
        }
        if have.len() > self.saved {
            match self.write(have) {
                Ok(()) => self.saved = have.len(),
                Err(_) => self.discard(),
            }
        }
    }

    /// The bytes go to their own place in the file, so two launchers that load the same file write the same.
    fn write(&self, have: &[u8]) -> std::io::Result<()> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file: File = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.path)?;
        file.seek(SeekFrom::Start(self.saved as u64))?;
        file.write_all(&have[self.saved..])
    }

    fn discard(&mut self) {
        std::fs::remove_file(&self.path).ok();
        self.saved = 0;
    }
}

/// The file wanted and who hears about it.
pub(crate) struct Download<'a> {
    pub what: &'a str,
    pub size: u64,
    pub sha256: &'a str,
    pub limits: Limits,
    /// Whether the server said it can send the rest of a file.
    resumes: bool,
    partial: Option<(Partial, Vec<u8>)>,
    started: Instant,
    said: Instant,
    out: &'a dyn Fn(&str),
}

impl Drop for Download<'_> {
    fn drop(&mut self) {
        running().remove(self.what);
    }
}

impl<'a> Download<'a> {
    pub(crate) fn new(
        what: &'a str,
        size: u64,
        sha256: &'a str,
        limits: Limits,
        out: &'a dyn Fn(&str),
    ) -> Self {
        let now = Instant::now();
        let new = Self {
            what,
            size,
            sha256,
            limits,
            resumes: false,
            partial: None,
            started: now,
            said: now,
            out,
        };
        new.note(0);
        new
    }

    /// Keeps what arrives in `folder`, and goes on from what an earlier start left there of the same file.
    pub(crate) fn keeping(mut self, folder: &Path, version: &str) -> Self {
        let (partial, have) = Partial::open(folder, version, self.sha256, self.size);
        self.note(have.len() as u64);
        self.partial = Some((partial, have));
        self
    }

    fn note(&self, done: u64) -> Progress {
        let at = Progress {
            done,
            size: self.size,
        };
        running().insert(self.what.to_owned(), at);
        at
    }

    fn arrived(&mut self, done: u64) {
        let at = self.note(done);
        if self.said.elapsed() >= SAY_EVERY {
            self.said = Instant::now();
            (self.out)(&format!("{}: downloading it: {at}", self.what));
        }
    }

    fn left(&self) -> Duration {
        self.limits.total.saturating_sub(self.started.elapsed())
    }

    fn overdue(&self) -> ApiError {
        ApiError::network(format!("it did not finish within {}", span(self.limits.total)))
    }

    /// The file from the requests `ask` makes. A failed one is followed by another after the waits of `retry`: as
    /// many in a row as it has waits when they bring nothing new, and at most [`TRIES`] such in all. Bytes of a server
    /// that cannot send the rest are lost with the request: the file starts over once per [`Limits::restarts`]. Parts
    /// that do not go together are thrown away once.
    pub(crate) fn tried(
        &mut self,
        retry: &Retry,
        ask: impl Fn() -> Result<RequestBuilder<WithoutBody>, ApiError>,
    ) -> Result<Vec<u8>, ApiError> {
        let (mut partial, mut have) = match self.partial.take() {
            Some((partial, have)) => (Some(partial), have),
            None => (None, Vec::new()),
        };
        self.resumes = !have.is_empty();
        let (mut most, mut fruitless, mut wasted, mut thrown) = (have.len(), 0, 0, false);
        let mut restarts = self.limits.restarts.into_iter();
        loop {
            let e = match ask()
                .and_then(|request| self.once(request, &mut have, self.limits.total, partial.as_mut()))
            {
                Ok(()) => return Ok(have),
                Err(e) => e,
            };
            if let Some(partial) = &mut partial {
                partial.save(if self.resumes { &have } else { &[] });
            }
            if have.len() > most {
                (most, fruitless) = (have.len(), 0);
            } else {
                (fruitless, wasted) = (fruitless + 1, wasted + 1);
            }
            if have.is_empty() && self.resumes && most > 0 && !thrown {
                (most, thrown) = (0, true);
            }
            let again = !retry.backoff.is_empty()
                && retryable(&e)
                && !(retry.online_only && e.offline)
                && wasted < TRIES;
            let lost = !have.is_empty() && !self.resumes;
            let wait = match (again, lost) {
                (false, _) => None,
                (true, true) => restarts.next().map(spread),
                (true, false) => retry.backoff.get(fruitless.max(1) - 1).copied(),
            };
            let Some(wait) = wait.filter(|wait| self.left() > *wait) else {
                let goes_on = partial.is_some_and(|p| p.saved > 0);
                return Err(self.told(e, most as u64, goes_on));
            };
            (self.out)(&format!(
                "{}: downloading it failed at {} ({}); trying again in {} s",
                self.what,
                Progress {
                    done: have.len() as u64,
                    size: self.size
                },
                e.message,
                wait.as_millis() as f64 / 1000.0,
            ));
            if lost {
                have.clear();
            }
            std::thread::sleep(wait);
        }
    }

    /// `e` as the player reads it once no try is left; `goes_on` when the next start has the bytes of this one.
    fn told(&self, e: ApiError, most: u64, goes_on: bool) -> ApiError {
        if e.status != 0 || most == 0 {
            return e;
        }
        let at = Progress {
            done: most,
            size: self.size,
        };
        let next = if goes_on {
            "the next try goes on from there. If it keeps stopping, check your internet connection"
        } else {
            "check your internet connection"
        };
        ApiError {
            message: format!("the download stopped at {at} ({}); {next}", e.message),
            ..e
        }
    }

    /// The file from one request to another place than the server, which gets a quarter of the time at most.
    pub(crate) fn elsewhere(&mut self, request: RequestBuilder<WithoutBody>) -> Result<Vec<u8>, ApiError> {
        let mut have = Vec::new();
        self.once(request, &mut have, self.limits.total / 4, None)?;
        Ok(have)
    }

    /// One request of at most `most`, for the bytes after the ones in `have`. What arrives is added to them, also when
    /// the request fails; an answer with the whole file, or bytes that do not go together, start `have` over. `partial`
    /// follows it on disk when the server can send the rest later.
    fn once(
        &mut self,
        request: RequestBuilder<WithoutBody>,
        have: &mut Vec<u8>,
        most: Duration,
        mut partial: Option<&mut Partial>,
    ) -> Result<(), ApiError> {
        let left = self.left().min(most);
        if left.is_zero() {
            return Err(self.overdue());
        }
        let mut request = request
            .header("User-Agent", "swofty-launcher")
            .header("Accept-Encoding", "identity");
        let from = have.len() as u64;
        if from > 0 {
            request = request
                .header("Range", format!("bytes={from}-"))
                .header("If-Range", format!("\"{}\"", self.sha256));
        }
        let sent = request
            .config()
            .timeout_global(Some(left))
            .timeout_connect(Some(self.limits.connect))
            .timeout_per_read(Some(self.limits.idle))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .call();
        let mut response = sent.map_err(|e| ApiError {
            offline: no_way(&e),
            ..ApiError::network(self.reason("couldn't reach the server", &e))
        })?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim().to_owned())
        };
        if matches!(status, 200 | 206) {
            self.resumes = status == 206 || header("accept-ranges").is_some_and(|v| v == "bytes");
        }
        let continues =
            status == 206 && from > 0 && header("content-range").is_some_and(|v| v == self.range_from(from));
        if status == 200 {
            have.clear();
        } else if !continues {
            let retry_after = header("retry-after").and_then(|v| v.parse().ok());
            if matches!(status, 206 | 416) {
                have.clear();
                return Err(ApiError::network("the server sent another part of the file"));
            }
            let body = response
                .body_mut()
                .with_config()
                .limit(REFUSAL_MAX)
                .read_to_vec()
                .unwrap_or_default();
            let mut e = ApiError::from_body(status, &String::from_utf8_lossy(&body));
            e.retry_after = e.retry_after.or(retry_after);
            return Err(e);
        }
        let mut body = response.body_mut().as_reader();
        let mut buffer = vec![0; 32 * 1024];
        loop {
            let n = match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    let e = ureq::Error::from(e);
                    return Err(ApiError::network(self.reason("the connection was lost", &e)));
                }
            };
            have.extend_from_slice(&buffer[..n]);
            if have.len() as u64 > self.size {
                have.clear();
                return Err(ApiError::network(format!(
                    "the file is longer than the {} bytes expected",
                    self.size
                )));
            }
            self.arrived(have.len() as u64);
            if let Some(partial) = &mut partial
                && self.resumes
                && (have.len() < partial.saved || have.len() - partial.saved >= KEEP_EVERY)
            {
                partial.save(have);
            }
        }
        if continues && (have.len() as u64 != self.size || sha256_bytes(have) != self.sha256) {
            have.clear();
            return Err(ApiError::network("the parts of the file do not go together"));
        }
        Ok(())
    }

    fn range_from(&self, from: u64) -> String {
        format!("bytes {from}-{}/{}", self.size - 1, self.size)
    }

    fn reason(&self, otherwise: &str, e: &ureq::Error) -> String {
        match e {
            ureq::Error::Timeout(ureq::Timeout::Global) => self.overdue().message,
            ureq::Error::Timeout(ureq::Timeout::PerRead) => {
                format!("nothing arrived for {}", span(self.limits.idle))
            }
            e => format!("{otherwise}: {e}"),
        }
    }
}

/// `wait` and up to as much again.
fn spread(wait: Duration) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let mixed = now.wrapping_mul(2_654_435_761) ^ std::process::id().wrapping_mul(40_503);
    wait + wait.mul_f64(f64::from(mixed % 1_000) / 1_000.0)
}

fn span(time: Duration) -> String {
    match time.as_secs() {
        s if s >= 120 && s % 60 == 0 => format!("{} minutes", s / 60),
        s if s >= 1 => format!("{s} seconds"),
        _ => format!("{} ms", time.as_millis()),
    }
}

#[cfg(test)]
mod tests;
