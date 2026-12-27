//! On Linux the slots live in the `swofty-ads` helper, as child windows of the
//! launcher's X11 window, so the launcher itself never links WebKitGTK. With no
//! helper, no WebKitGTK or a Wayland window there are no slots.

use super::{Area, Skip, Unit};
use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use swofty_ads::{Command as Line, Event};

/// The helper opens its slots itself, so nothing is opened here.
pub(super) enum Opener {}

impl Opener {
    pub(super) fn open(self) -> Option<View> {
        match self {}
    }
}

pub(super) enum View {}

pub(super) enum Closing {}

impl Closing {
    pub(super) fn finish(self) -> bool {
        match self {}
    }
}

pub(super) struct Backend {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Arc<Mutex<Vec<Event>>>,
    /// The slots the helper was asked to show and not yet to close.
    asked: HashSet<Unit>,
}

impl Backend {
    pub(super) fn start(window: &Window, data: &Path) -> Result<Self, Skip> {
        let handle = HasWindowHandle::window_handle(window).map_err(|_| Skip::Quiet)?;
        let parent = match handle.as_raw() {
            RawWindowHandle::Xcb(h) => u64::from(h.window.get()),
            RawWindowHandle::Xlib(h) => h.window,
            _ => {
                crate::app::app_log::note("no ad slots: the window isn't on X11");
                return Err(Skip::Quiet);
            }
        };
        let helper = helper().ok_or(Skip::Quiet)?;
        let dir = data.join("ads");
        if let Err(e) = super::writable(&dir) {
            crate::app::app_log::note(&format!("no ad slots: {} can't be written: {e}", dir.display()));
            return Err(Skip::Unwritable);
        }
        let log = std::fs::File::create(dir.join("helper.log")).map(Stdio::from);
        let mut child = Command::new(&helper)
            .arg("--parent")
            .arg(parent.to_string())
            .arg("--data")
            .arg(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log.unwrap_or_else(|_| Stdio::null()))
            .spawn()
            .map_err(|e| {
                crate::app::app_log::note(&format!("no ad slots: {} didn't start: {e}", helper.display()));
                Skip::Quiet
            })?;
        let stdin = child.stdin.take();
        let events = Arc::new(Mutex::new(Vec::new()));
        if let Some(stdout) = child.stdout.take() {
            let events = events.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some(event) = Event::parse(&line)
                        && let Ok(mut events) = events.lock()
                    {
                        events.push(event);
                    }
                }
            });
        }
        Ok(Self {
            child,
            stdin,
            events,
            asked: HashSet::new(),
        })
    }

    pub(super) fn events(&mut self) -> Vec<Event> {
        self.events
            .lock()
            .map(|mut e| std::mem::take(&mut *e))
            .unwrap_or_default()
    }

    pub(super) fn show(&mut self, unit: Unit, url: &str, area: Area, scale: f32) -> Option<Opener> {
        self.asked.insert(unit);
        self.send(&Line::Show {
            slot: unit.key().into(),
            url: url.into(),
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            scale: f64::from(scale),
        });
        None
    }

    pub(super) fn hide(&mut self, unit: Unit) {
        self.send(&Line::Hide {
            slot: unit.key().into(),
        });
    }

    pub(super) fn close(&mut self, unit: Unit) -> Option<Closing> {
        self.asked.remove(&unit);
        self.send(&Line::Close {
            slot: unit.key().into(),
        });
        None
    }

    pub(super) fn adopt(&mut self, _: Unit, view: Option<View>) {
        if let Some(view) = view {
            match view {}
        }
    }

    /// Child windows move with the launcher's window.
    pub(super) fn moved(&mut self, _: impl Iterator<Item = (Unit, Area)>) {}

    /// The helper's pages aren't told.
    pub(super) fn minimised(&mut self, _: bool) {}

    pub(super) fn open(&self) -> usize {
        self.asked.len()
    }

    fn send(&mut self, line: &Line) {
        let Some(stdin) = &mut self.stdin else {
            return;
        };
        if stdin
            .write_all(line.line().as_bytes())
            .and_then(|()| stdin.flush())
            .is_err()
        {
            self.stdin = None;
            crate::app::app_log::note("the ad helper stopped");
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.try_wait();
    }
}

/// `SWOFTY_ADS_HELPER`, else `swofty-ads` beside the launcher.
fn helper() -> Option<PathBuf> {
    let path = match std::env::var_os("SWOFTY_ADS_HELPER") {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe().ok()?.with_file_name("swofty-ads"),
    };
    if path.is_file() {
        Some(path)
    } else {
        crate::app::app_log::note(&format!("no ad slots: {} is missing", path.display()));
        None
    }
}
