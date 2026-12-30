//! The connections to the launcher's own server that are kept open between requests.
//!
//! Requests that follow each other within a few seconds share a connection; one nobody has asked for since is closed
//! here, by [`Pool::sweep`], because the server's proxy carries every launcher's open connections and has a limit.
//! Only a request that changes nothing goes through the pool, a `GET` or a [`post_that_reads`]: a kept connection can
//! be dead by the time it is used, and the request is then sent again without asking.

use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ureq::middleware::MiddlewareNext;
use ureq::typestate::{WithBody, WithoutBody};
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, Transport};
use ureq::{Agent, Body, RequestBuilder, SendBody, http};

/// How long after a request its connection may wait for the next. Requests come in bursts within this, and nothing
/// repeats so soon that a longer wait would save a connection.
const IDLE: Duration = Duration::from_secs(3);
/// The same for a request the server holds open for up to 25 seconds and that is then asked again at once.
const HELD: Duration = Duration::from_secs(30);

static SHARED: Pool = Pool::new(IDLE);
static HOLDING: Pool = Pool::new(HELD);

thread_local! {
    /// Whether the request this thread sends opened a connection of its own.
    static DIALLED: Cell<bool> = const { Cell::new(false) };
}

/// A `GET` of `url`, over a kept connection when it is on the launcher's own server.
pub fn get(url: &str) -> RequestBuilder<WithoutBody> {
    from(&SHARED, url)
}

/// [`get`] for a request the server answers only when it has something to say, one after the other: they keep a
/// connection of their own.
pub fn get_held(url: &str) -> RequestBuilder<WithoutBody> {
    from(&HOLDING, url)
}

/// Sends `body` to `url` by `POST`, over a kept connection when it is on the launcher's own server. Only for a request
/// that changes nothing there: it is sent again when the kept connection turned out to be closed. `dress` sets the
/// headers and limits.
pub fn post_that_reads(
    url: &str,
    body: &[u8],
    dress: impl Fn(RequestBuilder<WithBody>) -> RequestBuilder<WithBody>,
) -> Result<http::Response<Body>, ureq::Error> {
    if within(url, &crate::catalog::base_url()) {
        post_over(&SHARED, url, body, dress)
    } else {
        dress(ureq::post(url)).send(body)
    }
}

fn post_over(
    pool: &'static Pool,
    url: &str,
    body: &[u8],
    dress: impl Fn(RequestBuilder<WithBody>) -> RequestBuilder<WithBody>,
) -> Result<http::Response<Body>, ureq::Error> {
    DIALLED.set(false);
    match dress(pool.agent().post(url)).send(body) {
        Err(e) if !DIALLED.get() && was_closed(&e) => dress(alone().post(url)).send(body),
        done => done,
    }
}

fn from(pool: &'static Pool, url: &str) -> RequestBuilder<WithoutBody> {
    if within(url, &crate::catalog::base_url()) {
        pool.agent().get(url)
    } else {
        ureq::get(url)
    }
}

fn within(url: &str, server: &str) -> bool {
    url.strip_prefix(server)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
}

/// `wait`, or up to three tenths longer, so that launchers which started waiting together don't ask together.
pub fn spread(wait: Duration) -> Duration {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let lot = RandomState::new().build_hasher().finish() % 1000;
    wait.mul_f64(1.0 + 0.3 * lot as f64 / 1000.0)
}

/// Connections that are closed once nobody has asked for one for `idle`.
struct Pool {
    idle: Duration,
    /// The agent that holds them, and when it was last asked for.
    open: Mutex<Option<(Agent, Instant)>>,
}

impl Pool {
    const fn new(idle: Duration) -> Self {
        Self {
            idle,
            open: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<(Agent, Instant)>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn agent(&'static self) -> Agent {
        let mut open = self.lock();
        if let Some((agent, last)) = &mut *open {
            *last = Instant::now();
            return agent.clone();
        }
        let agent = keeping(self.idle);
        let sweeper = std::thread::Builder::new()
            .name("connections".into())
            .spawn(move || self.sweep());
        // Without the thread nothing would close them, so nothing is kept.
        if sweeper.is_ok() {
            *open = Some((agent.clone(), Instant::now()));
        }
        agent
    }

    /// Lets go of the agent once it has been idle, and ends. That closes the connections waiting in it; one still in
    /// use closes when its answer has been read.
    fn sweep(&self) {
        loop {
            let mut open = self.lock();
            let Some((_, last)) = &*open else {
                return;
            };
            let left = self.idle.saturating_sub(last.elapsed());
            if left.is_zero() {
                let agent = open.take();
                drop(open);
                drop(agent);
                return;
            }
            drop(open);
            std::thread::sleep(left);
        }
    }
}

fn keeping(idle: Duration) -> Agent {
    let config = Agent::config_builder()
        .max_idle_age(idle)
        .max_idle_connections_per_host(2)
        .middleware(once_more)
        .build();
    Agent::with_parts(config, Dial::shared(), DefaultResolver::default())
}

/// An agent that opens a new connection for its request and keeps none.
fn alone() -> Agent {
    let config = Agent::config_builder().max_idle_connections(0).build();
    Agent::with_parts(config, Dial::shared(), DefaultResolver::default())
}

/// Sends a `GET` again over a new connection when the kept one it was sent over turned out to be closed.
fn once_more(
    request: http::Request<SendBody>,
    next: MiddlewareNext,
) -> Result<http::Response<Body>, ureq::Error> {
    if request.method() != http::Method::GET {
        return next.handle(request);
    }
    let (parts, body) = request.into_parts();
    let again = parts.clone();
    DIALLED.set(false);
    match next.handle(http::Request::from_parts(parts, body)) {
        Err(e) if !DIALLED.get() && was_closed(&e) => alone().run(http::Request::from_parts(again, ())),
        done => done,
    }
}

fn was_closed(e: &ureq::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, NotConnected, UnexpectedEof};
    matches!(e, ureq::Error::Io(e) if matches!(
        e.kind(),
        BrokenPipe | ConnectionAborted | ConnectionReset | NotConnected | UnexpectedEof
    ))
}

/// The usual connector, one for all agents here: it holds the TLS sessions, so a new connection resumes the last one
/// instead of the server proving itself again.
#[derive(Debug, Clone)]
struct Dial(Arc<DefaultConnector>);

impl Dial {
    fn shared() -> Self {
        static ONE: std::sync::OnceLock<Dial> = std::sync::OnceLock::new();
        ONE.get_or_init(|| Self(Arc::default())).clone()
    }
}

impl Connector for Dial {
    type Out = Box<dyn Transport>;

    fn connect(
        &self,
        details: &ConnectionDetails,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        DIALLED.set(true);
        let mut addrs = details.resolver.empty();
        for addr in details.addrs.iter() {
            addrs.push(*addr);
        }
        // ureq keeps TLS sessions only for a request without settings of its own, in case those are TLS settings; none
        // here are.
        let plain = ConnectionDetails {
            uri: details.uri,
            addrs,
            config: details.config,
            request_level: false,
            resolver: details.resolver,
            now: details.now,
            timeout: details.timeout,
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: details.register_shutdown.clone(),
        };
        self.0.connect(&plain, chained)
    }
}

#[cfg(test)]
mod tests;
