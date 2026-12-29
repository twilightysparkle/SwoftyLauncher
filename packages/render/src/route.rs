//! What the render process answers on the `swofty-render` scheme. The add-on's folder is the root: a request
//! reaches only a file inside it, symlinks resolved, and `/__swofty/*` is the service's own. Nothing else is
//! served, and the webview may navigate nowhere else.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::job;
use crate::pack::{MAX_COUNT, MAX_FRAME};

pub const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; script-src 'self'; connect-src 'self'";
pub const RENDER_JS: &str = include_str!("render.js");
/// The longest error text the page can report.
pub const MAX_ERROR: usize = 2000;

/// The page's origin. wry serves a custom scheme from `http://<scheme>.<host>` on Windows.
#[cfg(windows)]
pub const ORIGIN: &str = "http://swofty-render.localhost";
#[cfg(not(windows))]
pub const ORIGIN: &str = "swofty-render://localhost";

/// Set before the page's scripts on Linux, where WebKitGTK gives the scheme no request bodies: `render.js` sends
/// through the webview's IPC there, frames as base64, and waits for each answer.
pub const IPC_FLAG: &str = "Object.defineProperty(window, '__swoftyRenderIpc', { value: true });";

/// The address of `page`, which [`job::valid_relative`] passed.
pub fn page_url(page: &str) -> String {
    let mut url = format!("{ORIGIN}/");
    for b in page.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    url
}

/// Whether the webview may navigate to `url`: only to the page's own origin.
pub fn allowed_url(url: &str) -> bool {
    url.strip_prefix(ORIGIN).is_some_and(|rest| rest.starts_with('/'))
}

/// Percent-decodes a request path. `None` for a bad escape or text that isn't UTF-8.
pub fn decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map" | "geojson") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("avif") => "image/avif",
        Some("svg") => "image/svg+xml",
        Some("ktx2") => "image/ktx2",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("glb") => "model/gltf-binary",
        Some("gltf") => "model/gltf+json",
        Some("txt" | "glsl" | "vert" | "frag" | "csv") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub mime: &'static str,
    pub body: Vec<u8>,
}

fn reply(status: u16) -> Reply {
    Reply {
        status,
        mime: "text/plain; charset=utf-8",
        body: Vec::new(),
    }
}

fn ok(mime: &'static str, body: Vec<u8>) -> Reply {
    Reply {
        status: 200,
        mime,
        body,
    }
}

/// What the page told the launcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Prepared(u32),
    Frame(u32, Vec<u8>),
    Error(String),
    Done,
}

#[derive(Debug)]
struct Progress {
    frames: Option<u32>,
    next: u32,
    over: bool,
}

/// Serves one job's page and checks the order of what it sends.
#[derive(Debug)]
pub struct Router {
    root: PathBuf,
    job: Vec<u8>,
    progress: Mutex<Progress>,
}

impl Router {
    pub fn new(root: &Path, input: &serde_json::Value, start: u32) -> std::io::Result<Self> {
        let root = std::fs::canonicalize(root)?;
        let job = serde_json::to_vec(&serde_json::json!({ "input": input, "start": start }))?;
        Ok(Self {
            root,
            job,
            progress: Mutex::new(Progress {
                frames: None,
                next: start,
                over: false,
            }),
        })
    }

    /// A GET: `render.js`, the job, or a file inside the add-on's folder.
    pub fn get(&self, raw_path: &str) -> Reply {
        let Some(path) = decode(raw_path) else {
            return reply(400);
        };
        match path.as_str() {
            "/__swofty/render.js" => ok("text/javascript; charset=utf-8", RENDER_JS.as_bytes().to_vec()),
            "/__swofty/job" => ok("application/json", self.job.clone()),
            p if p.starts_with("/__swofty/") => reply(404),
            p => {
                // The rules of a job's page path, then symlinks resolved and checked to stay inside.
                let relative = p.strip_prefix('/').unwrap_or(p);
                let found = job::inside(&self.root, relative)
                    .and_then(|file| std::fs::read(&file).ok().map(|body| (body, file)));
                match found {
                    Some((body, file)) => ok(mime(&file), body),
                    None => reply(404),
                }
            }
        }
    }

    /// A POST to `/__swofty/<kind>`. A refused message ends the render: it comes back as [`Said::Error`].
    pub fn post(&self, raw_path: &str, query: Option<&str>, body: Vec<u8>) -> (Reply, Option<Said>) {
        let Some(kind) = decode(raw_path).and_then(|p| p.strip_prefix("/__swofty/").map(str::to_owned))
        else {
            return (reply(404), None);
        };
        let i = query
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("i=")))
            .and_then(|v| v.parse().ok());
        match self.said(&kind, i, body) {
            Ok(said) => (reply(204), Some(said)),
            Err(text) => (reply(400), Some(Said::Error(text))),
        }
    }

    /// One message from the page, by POST or IPC.
    pub fn said(&self, kind: &str, i: Option<u32>, body: Vec<u8>) -> Result<Said, String> {
        let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if p.over {
            return Err("the page sent more after the render ended".into());
        }
        let said = match kind {
            "prepared" => prepared(&mut p, &body),
            "frame" => frame(&mut p, i, body),
            "error" => {
                let text = String::from_utf8_lossy(&body);
                let text = match text.char_indices().nth(MAX_ERROR) {
                    Some((at, _)) => text[..at].to_owned(),
                    None => text.into_owned(),
                };
                p.over = true;
                Ok(Said::Error(text))
            }
            "done" => match p.frames {
                Some(frames) if p.next == frames => {
                    p.over = true;
                    Ok(Said::Done)
                }
                Some(frames) => Err(format!("the page finished at frame {} of {frames}", p.next)),
                None => Err("the page finished before prepare".into()),
            },
            _ => Err(format!("unknown message {}", job::short(kind))),
        };
        if said.is_err() {
            p.over = true;
        }
        said
    }
}

fn prepared(p: &mut Progress, body: &[u8]) -> Result<Said, String> {
    if p.frames.is_some() {
        return Err("prepare answered twice".into());
    }
    let frames = serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("frames")?.as_u64())
        .filter(|n| (1..=u64::from(MAX_COUNT)).contains(n))
        .ok_or("prepare must give 1 to 1500 frames")? as u32;
    if p.next > frames {
        return Err(format!(
            "prepare gave {frames} frames, fewer than the {} already made",
            p.next
        ));
    }
    p.frames = Some(frames);
    Ok(Said::Prepared(frames))
}

fn frame(p: &mut Progress, i: Option<u32>, body: Vec<u8>) -> Result<Said, String> {
    let frames = p.frames.ok_or("a frame before prepare")?;
    if i != Some(p.next) {
        return Err(format!(
            "frame {} out of order, {} expected",
            i.map_or(-1, i64::from),
            p.next
        ));
    }
    if p.next >= frames {
        return Err("more frames than prepare gave".into());
    }
    if body.is_empty() || body.len() > MAX_FRAME {
        return Err(format!("frame {} is empty or over 2 MiB", p.next));
    }
    let i = p.next;
    p.next += 1;
    Ok(Said::Frame(i, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn router(dir: &TempDir, start: u32) -> Router {
        let root = dir.path().join("addon");
        std::fs::create_dir_all(root.join("web/assets")).unwrap();
        std::fs::write(root.join("web/index.html"), "<!doctype html>").unwrap();
        std::fs::write(root.join("web/assets/earth map.webp"), "RIFF").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "secret").unwrap();
        Router::new(&root, &serde_json::json!({"event": "Australia"}), start).unwrap()
    }

    #[test]
    fn the_page_render_js_and_the_job_are_served() {
        let dir = TempDir::new("route-get");
        let r = router(&dir, 12);
        let page = r.get("/web/index.html");
        assert_eq!((page.status, page.mime), (200, "text/html; charset=utf-8"));
        assert_eq!(page.body, b"<!doctype html>");
        let asset = r.get("/web/assets/earth%20map.webp");
        assert_eq!((asset.status, asset.mime), (200, "image/webp"));
        let js = r.get("/__swofty/render.js");
        assert_eq!(js.status, 200);
        assert!(String::from_utf8(js.body).unwrap().contains("swoftyRender"));
        let job: serde_json::Value = serde_json::from_slice(&r.get("/__swofty/job").body).unwrap();
        assert_eq!(
            job,
            serde_json::json!({"input": {"event": "Australia"}, "start": 12})
        );
        assert_eq!(r.get("/__swofty/other").status, 404);
    }

    #[test]
    fn nothing_outside_the_addon_folder_is_served() {
        let dir = TempDir::new("route-confine");
        let r = router(&dir, 0);
        let absolute = format!("/{}", dir.path().join("secret.txt").display());
        for path in [
            "/../secret.txt",
            "/web/../../secret.txt",
            "/web/%2e%2e/%2e%2e/secret.txt",
            "/web/..%2f..%2fsecret.txt",
            "/web%5c..%5c..%5csecret.txt",
            "/%2e%2e%5csecret.txt",
            absolute.as_str(),
            "//etc/passwd",
            "/C:/Windows/win.ini",
            "/web/index.html%00.png",
            "/web/",
            "/web",
            "/",
            "/missing.html",
            "/%zz",
            "/%ff",
        ] {
            assert_eq!(r.get(path).status / 100, 4, "{path}");
            assert!(r.get(path).body.is_empty(), "{path}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_addon_is_not_followed() {
        let dir = TempDir::new("route-symlink");
        let r = router(&dir, 0);
        let web = dir.path().join("addon/web");
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), web.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(dir.path(), web.join("up")).unwrap();
        assert_eq!(r.get("/web/link.txt").status, 404);
        assert_eq!(r.get("/web/up/secret.txt").status, 404);
        std::os::unix::fs::symlink(web.join("index.html"), web.join("same.html")).unwrap();
        assert_eq!(r.get("/web/same.html").status, 200);
    }

    #[test]
    fn navigation_stays_on_the_pages_origin() {
        assert!(allowed_url(&page_url("web/index.html")));
        assert!(allowed_url(&format!("{ORIGIN}/web/other.html?x=1#y")));
        let lookalikes = [
            format!("{ORIGIN}.evil.com/"),
            format!("{ORIGIN}:8080/"),
            format!("{ORIGIN}@evil.com/"),
        ];
        for url in [
            "https://example.com/",
            "http://localhost/",
            "file:///etc/passwd",
            "about:blank",
            "data:text/html,hi",
            "javascript:alert(1)",
            ORIGIN,
        ]
        .into_iter()
        .chain(lookalikes.iter().map(String::as_str))
        {
            assert!(!allowed_url(url), "{url}");
        }
    }

    #[test]
    fn page_urls_escape_what_a_path_may_not_hold() {
        assert_eq!(
            page_url("web/f1tools/index.html"),
            format!("{ORIGIN}/web/f1tools/index.html")
        );
        assert_eq!(
            page_url("web/a b#c?.html"),
            format!("{ORIGIN}/web/a%20b%23c%3F.html")
        );
        assert_eq!(decode("/web/a%20b%23c%3F.html").unwrap(), "/web/a b#c?.html");
    }

    #[test]
    fn a_render_goes_prepare_frames_done_in_order() {
        let dir = TempDir::new("route-order");
        let r = router(&dir, 1);
        let (reply, said) = r.post("/__swofty/prepared", None, br#"{"frames":3}"#.to_vec());
        assert_eq!((reply.status, said), (204, Some(Said::Prepared(3))));
        let (_, said) = r.post("/__swofty/frame", Some("i=1"), b"one".to_vec());
        assert_eq!(said, Some(Said::Frame(1, b"one".to_vec())));
        assert_eq!(
            r.said("frame", Some(2), b"two".to_vec()),
            Ok(Said::Frame(2, b"two".to_vec()))
        );
        assert_eq!(r.said("done", None, Vec::new()), Ok(Said::Done));
        assert!(r.said("frame", Some(3), b"x".to_vec()).is_err());
    }

    /// A message the page sends: kind, frame index, body.
    type Step = (&'static str, Option<u32>, Vec<u8>);

    #[test]
    fn out_of_order_or_oversize_messages_end_the_render() {
        let dir = TempDir::new("route-refuse");
        let cases: [&[Step]; 7] = [
            &[("frame", Some(0), b"x".to_vec())],
            &[
                ("prepared", None, br#"{"frames":2}"#.to_vec()),
                ("frame", Some(1), b"x".to_vec()),
            ],
            &[("prepared", None, br#"{"frames":0}"#.to_vec())],
            &[("prepared", None, br#"{"frames":1501}"#.to_vec())],
            &[
                ("prepared", None, br#"{"frames":1}"#.to_vec()),
                ("prepared", None, br#"{"frames":1}"#.to_vec()),
            ],
            &[
                ("prepared", None, br#"{"frames":1}"#.to_vec()),
                ("frame", Some(0), vec![0; MAX_FRAME + 1]),
            ],
            &[
                ("prepared", None, br#"{"frames":2}"#.to_vec()),
                ("done", None, Vec::new()),
            ],
        ];
        for steps in cases {
            let r = router(&dir, 0);
            let (last, before) = steps.split_last().unwrap();
            for (kind, i, body) in before {
                assert!(r.said(kind, *i, body.clone()).is_ok(), "{kind}");
            }
            assert!(r.said(last.0, last.1, last.2.clone()).is_err(), "{}", last.0);
            assert!(
                r.said("error", None, b"late".to_vec()).is_err(),
                "nothing is taken after a refusal"
            );
        }
        let r = router(&dir, 0);
        let (reply, said) = r.post("/__swofty/teleport", None, Vec::new());
        assert_eq!(reply.status, 400);
        assert!(matches!(said, Some(Said::Error(_))));
        assert_eq!(r.post("/web/index.html", None, Vec::new()), (reply_404(), None));
    }

    fn reply_404() -> Reply {
        reply(404)
    }

    #[test]
    fn a_page_error_is_cut_to_2000_characters() {
        let dir = TempDir::new("route-error");
        let r = router(&dir, 0);
        let long = "é".repeat(5000);
        match r.said("error", None, long.into_bytes()) {
            Ok(Said::Error(text)) => assert_eq!(text.chars().count(), MAX_ERROR),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_resumed_render_starts_at_its_first_missing_frame() {
        let dir = TempDir::new("route-resume");
        let r = router(&dir, 5);
        assert!(r.said("prepared", None, br#"{"frames":4}"#.to_vec()).is_err());
        let r = router(&dir, 5);
        r.said("prepared", None, br#"{"frames":6}"#.to_vec()).unwrap();
        assert!(r.said("frame", Some(0), b"x".to_vec()).is_err());
        let r = router(&dir, 6);
        r.said("prepared", None, br#"{"frames":6}"#.to_vec()).unwrap();
        assert_eq!(r.said("done", None, Vec::new()), Ok(Said::Done));
    }

    #[test]
    fn files_get_their_types() {
        assert_eq!(mime(Path::new("a/engine.JS")), "text/javascript; charset=utf-8");
        assert_eq!(mime(Path::new("font.woff2")), "font/woff2");
        assert_eq!(mime(Path::new("noext")), "application/octet-stream");
    }

    #[test]
    fn the_csp_is_the_contracts() {
        assert_eq!(
            CSP,
            "default-src 'self'; img-src 'self' data: blob:; script-src 'self'; connect-src 'self'"
        );
    }
}
