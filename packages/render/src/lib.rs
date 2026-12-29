//! The render service: an add-on asks for a video from a web page it ships, and the launcher renders the page
//! frame by frame in a hidden webview while the player is not driving, then writes a `.swseq` pack the core plays.
//! How it works is in `docs/design/render.md`.
//!
//! The service ([`service`], [`supervisor`]) runs in `swofty run`, the process that follows the game. The webview
//! side is the `swofty-render-host` crate, in a process of its own: `swofty-launcher.exe render-host` on Windows and
//! `swofty-ads render` on Linux, which the supervisor kills whenever the game's gate closes.

pub mod cache;
pub mod file;
pub mod gate;
pub mod hostlog;
pub mod job;
pub mod memory;
pub mod pack;
pub mod process;
pub mod protocol;
pub mod route;
pub mod service;
pub mod state;
pub mod supervisor;

use std::path::PathBuf;

/// The custom scheme the page is served from.
pub const SCHEME: &str = "swofty-render";
/// `SWOFTY_NO_RENDER=1`: no host, every job `unavailable`.
pub const NO_RENDER_ENV: &str = "SWOFTY_NO_RENDER";
/// A render host to run instead of the one beside the running program.
pub const HOST_ENV: &str = "SWOFTY_RENDER_HOST";

/// Where the render service's files are under the launcher data folder.
#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
}

impl Paths {
    pub fn new(data: impl Into<PathBuf>) -> Self {
        Self { data: data.into() }
    }

    pub fn render(&self) -> PathBuf {
        self.data.join("render")
    }

    pub fn jobs(&self) -> PathBuf {
        self.render().join("jobs")
    }

    pub fn job_dir(&self, addon: &str) -> PathBuf {
        self.jobs().join(addon)
    }

    pub fn job_file(&self, addon: &str, job: &str) -> PathBuf {
        self.job_dir(addon).join(format!("{job}.json"))
    }

    pub fn state_file(&self, addon: &str, job: &str) -> PathBuf {
        self.job_dir(addon).join(format!("{job}.state"))
    }

    pub fn cache(&self) -> PathBuf {
        self.data.join("cache").join("render")
    }

    pub fn pack(&self, addon: &str, job: &str) -> PathBuf {
        self.cache().join(addon).join(format!("{job}.swseq"))
    }

    pub fn gate(&self) -> PathBuf {
        self.render().join("gate")
    }

    pub fn host_log(&self) -> PathBuf {
        self.render().join("host.log")
    }

    /// The webview's own profile folder.
    pub fn webview(&self) -> PathBuf {
        self.render().join("webview")
    }

    /// The render process's stderr, replaced at each start.
    pub fn host_stderr(&self) -> PathBuf {
        self.render().join("host-stderr.log")
    }

    /// Held by the one service that renders for this data folder.
    pub fn service_lock(&self) -> PathBuf {
        self.render().join("service.lock")
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh folder under the temporary folder, removed when dropped.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("swofty-render-{name}-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A JPEG header with no image data, which passes the frame checks: SOI, APP0, SOF0 at `width`x`height`,
    /// SOS, a few bytes that differ per `i`, EOI. `pack.py` wrote `tests/fixtures/five-frames.swseq` from these.
    pub fn jpeg(i: u8, width: u16, height: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
        v.extend_from_slice(b"JFIF");
        v.extend_from_slice(&[0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
        let [h1, h0] = height.to_be_bytes();
        let [w1, w0] = width.to_be_bytes();
        v.extend_from_slice(&[
            0xFF, 0xC0, 0x00, 0x11, 0x08, h1, h0, w1, w0, 0x03, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1,
        ]);
        v.extend_from_slice(&[
            0xFF, 0xDA, 0x00, 0x0C, 0x03, 1, 0x00, 2, 0x11, 3, 0x11, 0x00, 0x3F, 0x00,
        ]);
        let fill = (u32::from(i) * 37 + 11) as u8 & 0x7F;
        v.extend(std::iter::repeat_n(fill, usize::from(i % 7) + 3));
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    pub fn frame(i: u8) -> Vec<u8> {
        jpeg(i, 1920, 1080)
    }
}
