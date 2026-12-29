//! One open launcher per data folder. The open one holds a lock the system frees however it ends, and a second start
//! asks it through a file to come to the front. Both files are beside the data folder, not in it, so moving that
//! folder isn't held up by them.

use std::ffi::OsString;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::process;

/// How long a second start waits for the open launcher, which may still be starting or just closing.
pub const PATIENCE: Duration = Duration::from_secs(10);
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// How long a second start waits for one that has no window any more and still leaves its room.
pub const CLOSING_PATIENCE: Duration = Duration::from_secs(40);

/// What the launcher holds while it is open.
#[derive(Debug)]
pub struct OneLauncher {
    lock: PathBuf,
    ask: PathBuf,
    closing: PathBuf,
    held: Option<File>,
    paused: bool,
}

/// What a start of the launcher finds.
#[derive(Debug)]
pub enum Start {
    /// No other launcher is open on this data folder.
    First(OneLauncher),
    /// The lock can't be used here, for this reason. The launcher opens as if it were the first.
    Unguarded(OneLauncher, String),
    /// The open launcher took the request and comes to the front.
    Shown,
    /// Another launcher is open and didn't answer.
    Silent,
}

enum Hold {
    Got,
    Taken,
    Failed(String),
}

/// `data` with its parent's links resolved. The folder's own link stays: a move puts one there, and the folder keeps
/// its name through it.
fn place(data: &Path) -> PathBuf {
    let data = std::path::absolute(data).unwrap_or_else(|_| data.to_path_buf());
    let (Some(parent), Some(name)) = (data.parent(), data.file_name()) else {
        return data;
    };
    std::fs::create_dir_all(parent).ok();
    match parent.canonicalize() {
        Ok(parent) => parent.join(name),
        Err(_) => data,
    }
}

fn beside(place: &Path, end: &str) -> PathBuf {
    let Some(name) = place.file_name() else {
        return place.join(end.trim_start_matches('.'));
    };
    let mut name = OsString::from(name);
    name.push(end);
    place.with_file_name(name)
}

fn request(page: Option<&str>) -> String {
    format!("{}\n{}", std::process::id(), page.unwrap_or_default())
}

impl OneLauncher {
    fn at(data: &Path) -> Self {
        let place = place(data);
        Self {
            lock: beside(&place, ".launcher.lock"),
            ask: beside(&place, ".launcher.open"),
            closing: beside(&place, ".launcher.closing"),
            held: None,
            paused: false,
        }
    }

    /// Starts as the launcher of `data`, or asks the open one to come to the front and open `page`.
    pub fn start(data: &Path, page: Option<&str>, patience: Duration) -> Start {
        let mut one = Self::at(data);
        match one.hold() {
            Hold::Got => return Start::First(one),
            Hold::Failed(why) => return Start::Unguarded(one, why),
            Hold::Taken => {}
        }
        let mut asked = false;
        let began = Instant::now();
        while began.elapsed() < patience || (began.elapsed() < CLOSING_PATIENCE && one.is_closing()) {
            asked = asked || one.ask_for(page).is_ok();
            if asked && matches!(one.ask.try_exists(), Ok(false)) {
                return Start::Shown;
            }
            // The open one was on its way out.
            if let Hold::Got = one.hold() {
                return Start::First(one);
            }
            std::thread::sleep(LOOK_AGAIN);
        }
        if std::fs::read_to_string(&one.ask).is_ok_and(|t| t == request(page)) {
            std::fs::remove_file(&one.ask).ok();
        }
        Start::Silent
    }

    fn hold(&mut self) -> Hold {
        let opened = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.lock);
        let file = match opened {
            Ok(file) => file,
            Err(e) => return Hold::Failed(e.to_string()),
        };
        match file.try_lock() {
            Ok(()) => {
                // Another start that still waits is answered by this one; any other request was for a launcher before.
                if self.waiting().is_none() {
                    std::fs::remove_file(&self.ask).ok();
                }
                std::fs::remove_file(&self.closing).ok();
                self.held = Some(file);
                self.paused = false;
                Hold::Got
            }
            Err(TryLockError::WouldBlock) => Hold::Taken,
            Err(TryLockError::Error(e)) => Hold::Failed(e.to_string()),
        }
    }

    /// The page of the request another start still waits on.
    fn waiting(&self) -> Option<String> {
        let text = std::fs::read_to_string(&self.ask).ok()?;
        let (pid, page) = text.split_once('\n')?;
        let pid = pid.parse().ok()?;
        (pid != std::process::id() && process::alive(pid)).then(|| page.to_owned())
    }

    fn ask_for(&self, page: Option<&str>) -> std::io::Result<()> {
        if page.is_none() && self.waiting().is_some_and(|page| !page.is_empty()) {
            return Ok(());
        }
        let mut part = self.ask.clone().into_os_string();
        part.push(format!(".{}", std::process::id()));
        std::fs::write(&part, request(page))?;
        std::fs::rename(&part, &self.ask).inspect_err(|_| {
            std::fs::remove_file(&part).ok();
        })
    }

    /// The page a second start asked for, empty for none, once per request. Taking it is the answer to that start.
    pub fn asked(&self) -> Option<String> {
        if self.held.is_none() || self.paused {
            return None;
        }
        let text = String::from_utf8_lossy(&std::fs::read(&self.ask).ok()?).into_owned();
        std::fs::remove_file(&self.ask).ok()?;
        Some(
            text.split_once('\n')
                .map_or_else(String::new, |(_, page)| page.trim().to_owned()),
        )
    }

    /// Says that this launcher only has to end, as when its window is closed and it still leaves its room, so the next
    /// start waits for that.
    pub fn close(&mut self) {
        self.paused = true;
        if self.held.is_some() {
            std::fs::write(&self.closing, std::process::id().to_string()).ok();
        }
    }

    fn is_closing(&self) -> bool {
        std::fs::read_to_string(&self.closing)
            .ok()
            .and_then(|pid| pid.trim().parse().ok())
            .is_some_and(process::alive)
    }

    /// Leaves requests alone while a copy that takes over is being started, so that copy waits for the lock instead
    /// of being told this launcher stays.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Lets the copy that takes over have the data folder.
    pub fn release(&mut self) {
        if let Some(file) = self.held.take() {
            // A program being started at this moment may hold a copy of the file, and closing ours alone keeps the lock.
            file.unlock().ok();
        }
    }

    /// Takes the data folder back when that copy didn't start. False when another launcher has it now.
    pub fn take_back(&mut self) -> bool {
        self.paused = false;
        if self.held.is_none() {
            return !matches!(self.hold(), Hold::Taken);
        }
        std::fs::remove_file(&self.closing).ok();
        true
    }
}

impl Drop for OneLauncher {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
#[path = "one_launcher_tests.rs"]
mod tests;
