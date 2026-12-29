//! The render process: `swofty-launcher.exe render-host --data <dir>` on Windows, `swofty-ads render --data <dir>`
//! on Linux. It shows the add-on's page in a webview no one sees, serves the page only from the add-on's folder
//! and `/__swofty/*`, and passes what the page sends to the render service (`swofty run`) on stdout.
//!
//! It does nothing until the service's `start` line, and ends itself, with everything it started, when the
//! heartbeat on stdin stops for 6 s, stdin closes, or the service's process is gone.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use wry::http::{Method, Request, Response};

use swofty_render::pack::MAX_FRAME;
use swofty_render::protocol::{FromHost, Start, ToHost};
use swofty_render::route::{CSP, Router, Said};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use self::linux as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as platform;

/// The heartbeat may stop for this long before the process ends itself.
pub const BEAT_TIMEOUT: Duration = Duration::from_secs(6);
/// The `start` line must come within this.
pub const START_TIMEOUT: Duration = Duration::from_secs(20);
pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;

static OUT: OnceLock<Mutex<Box<dyn Write + Send>>> = OnceLock::new();
static BORN: OnceLock<Instant> = OnceLock::new();
static LAST_LINE_MS: AtomicU64 = AtomicU64::new(0);

fn since_born_ms() -> u64 {
    BORN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Sends an event (and a frame's bytes) to the service. If the service can't be reached, the process ends.
pub fn emit(event: &FromHost, payload: &[u8]) {
    let Some(out) = OUT.get() else {
        return;
    };
    let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
    let sent = out
        .write_all(event.line().as_bytes())
        .and_then(|()| out.write_all(payload))
        .and_then(|()| out.flush());
    if sent.is_err() {
        die(4);
    }
}

/// Ends the process and the webview's processes at once.
pub fn die(code: i32) -> ! {
    platform::die(code)
}

fn arg(args: &[OsString], name: &str) -> Option<OsString> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).cloned()
}

/// Runs the render process. `args` follow the mode word (`render-host` or `render`).
pub fn main(args: &[OsString]) -> i32 {
    platform::prepare();
    BORN.get_or_init(Instant::now);
    let data = arg(args, "--data").map(PathBuf::from);
    let _ = OUT.set(Mutex::new(platform::protocol_out()));
    let (send_start, starts) = channel::<Start>();
    let reader = std::thread::Builder::new()
        .name("render-stdin".into())
        .spawn(move || read_stdin(send_start));
    if reader.is_err() {
        return 1;
    }
    let Ok(start) = starts.recv_timeout(START_TIMEOUT) else {
        return 3;
    };
    let Some(parent) = platform::Parent::open(start.parent) else {
        return 0;
    };
    let watchdog = std::thread::Builder::new()
        .name("render-watchdog".into())
        .spawn(move || watch(&parent));
    if watchdog.is_err() {
        return 1;
    }
    let paths = data.map(swofty_render::Paths::new);
    platform::run(start, paths)
}

/// Reads the service's lines. Stdin closing, or a line that isn't a command, ends the process.
fn read_stdin(send_start: Sender<Start>) {
    let mut send_start = Some(send_start);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        LAST_LINE_MS.store(since_born_ms(), Ordering::Relaxed);
        match ToHost::parse(&line) {
            Some(ToHost::Start(start)) => {
                if let Some(send) = send_start.take() {
                    let _ = send.send(start);
                }
            }
            Some(ToHost::Beat) => {}
            None => break,
        }
    }
    die(0);
}

/// Ends the process when the heartbeat stops or the service's process is gone.
fn watch(parent: &platform::Parent) {
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let quiet = since_born_ms().saturating_sub(LAST_LINE_MS.load(Ordering::Relaxed));
        if quiet > BEAT_TIMEOUT.as_millis() as u64 {
            die(5);
        }
        if !parent.alive() {
            die(6);
        }
    }
}

/// Answers a request on the `swofty-render` scheme: GET reaches the add-on's folder and `/__swofty/*`, POST only
/// `/__swofty/*`. Every answer carries the CSP.
pub fn respond(router: &Router, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let method = request.method().clone();
    let (status, mime, body) = if method == Method::GET || method == Method::HEAD {
        let reply = router.get(&path);
        let body = if method == Method::HEAD {
            Vec::new()
        } else {
            reply.body
        };
        (reply.status, reply.mime, body)
    } else if method == Method::POST {
        let (reply, said) = router.post(&path, query.as_deref(), request.into_body());
        if let Some(said) = said {
            tell(said);
        }
        (reply.status, reply.mime, reply.body)
    } else {
        (405, "text/plain; charset=utf-8", Vec::new())
    };
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Content-Security-Policy", CSP)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .header("Referrer-Policy", "no-referrer")
        .body(Cow::<'static, [u8]>::Owned(body))
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

/// Passes what the page said to the service. This blocks while the service is behind, and with it the page's
/// request: the page draws the next frame only after the launcher took this one.
pub fn tell(said: Said) {
    match said {
        Said::Prepared(frames) => emit(&FromHost::Prepared { frames }, &[]),
        Said::Frame(i, bytes) => emit(
            &FromHost::Frame {
                i,
                len: bytes.len() as u32,
            },
            &bytes,
        ),
        Said::Error(text) => emit(&FromHost::Error { text }, &[]),
        Said::Done => emit(&FromHost::Done, &[]),
    }
}

/// A message from `render.js` over the webview's IPC (Linux, where the scheme gets no request bodies).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IpcMessage {
    id: u64,
    kind: String,
    #[serde(default)]
    i: Option<u32>,
    #[serde(default)]
    b64: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// Handles an IPC message the way [`respond`] handles a POST. Returns the message id and the answer for
/// `window.__swoftyRenderAck`.
pub fn ipc(router: &Router, body: &str) -> Option<(u64, Result<(), String>)> {
    use base64::Engine;
    let message: IpcMessage = serde_json::from_str(body).ok()?;
    let bytes = match (message.b64, message.text) {
        (Some(b64), None) if b64.len() <= MAX_FRAME.div_ceil(3) * 4 => {
            base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|_| "bad base64".to_owned())
        }
        (Some(_), None) => Err("a frame over 2 MiB".to_owned()),
        (None, Some(text)) => Ok(text.into_bytes()),
        (None, None) => Ok(Vec::new()),
        (Some(_), Some(_)) => Err("a message with both bytes and text".to_owned()),
    };
    let said = bytes.and_then(|bytes| router.said(&message.kind, message.i, bytes));
    match said {
        Ok(said) => {
            tell(said);
            Some((message.id, Ok(())))
        }
        Err(why) => {
            tell(Said::Error(why.clone()));
            Some((message.id, Err(why)))
        }
    }
}

/// The script that answers an IPC message.
pub fn ack_script(id: u64, answer: &Result<(), String>) -> String {
    match answer {
        Ok(()) => format!("window.__swoftyRenderAck && window.__swoftyRenderAck({id}, true)"),
        Err(why) => format!(
            "window.__swoftyRenderAck && window.__swoftyRenderAck({id}, false, {})",
            serde_json::to_string(why).unwrap_or_else(|_| "\"refused\"".into())
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// A fresh folder under the temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("swofty-render-host-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn router(dir: &TempDir) -> Router {
        let root = dir.path().join("addon");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("index.html"), "<!doctype html>").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "secret").unwrap();
        Router::new(&root, &serde_json::json!({}), 0).unwrap()
    }

    fn request(method: Method, uri: &str, body: &[u8]) -> Request<Vec<u8>> {
        Request::builder()
            .method(method)
            .uri(uri)
            .body(body.to_vec())
            .unwrap()
    }

    #[test]
    fn every_answer_carries_the_csp_and_nothing_outside_is_served() {
        let dir = TempDir::new("host-respond");
        let r = router(&dir);
        let page = respond(
            &r,
            request(Method::GET, "swofty-render://localhost/index.html", b""),
        );
        assert_eq!(page.status(), 200);
        assert_eq!(page.headers()["Content-Security-Policy"], CSP);
        assert_eq!(page.headers()["Content-Type"], "text/html; charset=utf-8");
        assert_eq!(page.body().as_ref(), b"<!doctype html>");
        let windows_form = respond(
            &r,
            request(Method::GET, "http://swofty-render.localhost/index.html", b""),
        );
        assert_eq!(windows_form.status(), 200);
        let escape = respond(
            &r,
            request(Method::GET, "swofty-render://localhost/%2e%2e/secret.txt", b""),
        );
        assert_eq!(escape.status(), 404);
        assert!(escape.body().is_empty());
        assert_eq!(escape.headers()["Content-Security-Policy"], CSP);
        let put = respond(
            &r,
            request(Method::PUT, "swofty-render://localhost/index.html", b"x"),
        );
        assert_eq!(put.status(), 405);
        let head = respond(
            &r,
            request(Method::HEAD, "swofty-render://localhost/index.html", b""),
        );
        assert_eq!((head.status().as_u16(), head.body().len()), (200, 0));
        let post_file = respond(
            &r,
            request(Method::POST, "swofty-render://localhost/index.html", b"x"),
        );
        assert_eq!(post_file.status(), 404);
    }

    #[test]
    fn ipc_messages_follow_the_same_rules_as_posts() {
        let dir = TempDir::new("host-ipc");
        let r = router(&dir);
        assert_eq!(ipc(&r, "not json"), None);
        assert_eq!(
            ipc(
                &r,
                r#"{"id":1,"kind":"prepared","text":"{\"frames\":1}","extra":1}"#
            ),
            None
        );
        assert_eq!(
            ipc(&r, r#"{"id":2,"kind":"prepared","text":"{\"frames\":1}"}"#),
            Some((2, Ok(())))
        );
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"jpeg");
        assert_eq!(
            ipc(&r, &format!(r#"{{"id":3,"kind":"frame","i":0,"b64":"{b64}"}}"#)),
            Some((3, Ok(())))
        );
        assert!(matches!(
            ipc(&r, r#"{"id":4,"kind":"frame","i":1,"b64":"AAAA"}"#),
            Some((4, Err(_)))
        ));
        let r = router(&dir);
        let huge = "A".repeat(MAX_FRAME.div_ceil(3) * 4 + 4);
        assert!(matches!(
            ipc(&r, &format!(r#"{{"id":5,"kind":"frame","i":0,"b64":"{huge}"}}"#)),
            Some((5, Err(_)))
        ));
    }

    #[test]
    fn acks_are_plain_calls() {
        assert_eq!(
            ack_script(7, &Ok(())),
            "window.__swoftyRenderAck && window.__swoftyRenderAck(7, true)"
        );
        assert_eq!(
            ack_script(8, &Err("bad \"frame\"</script>".into())),
            r#"window.__swoftyRenderAck && window.__swoftyRenderAck(8, false, "bad \"frame\"</script>")"#
        );
    }
}
